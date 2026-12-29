//! Shared model and RFCOMM service selection rules for discovery.
//!
//! The public models come from `DeviceModel`, and the registry-backed mapping,
//! recorded service IDs and model codes come from `openscl4_models::registry`.
//! The legacy protocol layer is not consulted.

use std::collections::HashSet;

use openscl4_models::{ModelDriver, registry};
use openscq30_i18n::Translate;
use strum::VariantArray;
use uuid::{Uuid, uuid};

use crate::device_model::DeviceModel;

/// The serial-port profile used by the previous RFCOMM service strategy as
/// its final fallback.
pub const SERIAL_PORT_UUID: Uuid = uuid!("00001101-0000-1000-8000-00805f9b34fb");
const SOUNDCORE_VENDOR_UUID: u128 = 0x0cf12d31_fac3_4553_bd80_d6832e700000;
const SOUNDCORE_VENDOR_MASK: u128 = u128::MAX << 20;

/// Result of matching a discovered device to the supported public models.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelResolution {
    /// One supported public model matched unambiguously.
    Selected(DeviceModel),
    /// No supported model matched the discovered name and service metadata.
    Unknown,
    /// More than one supported model matched; the caller must not pick silently.
    Ambiguous {
        /// Matching models in catalog order.
        candidates: Vec<DeviceModel>,
    },
}

impl ModelResolution {
    /// Returns the selected model, if the resolution is unambiguous.
    pub fn selected_model(&self) -> Option<DeviceModel> {
        match self {
            Self::Selected(model) => Some(*model),
            Self::Unknown | Self::Ambiguous { .. } => None,
        }
    }
}

/// The RFCOMM service selected for a discovered device, together with the
/// model hint carried by the discovered service metadata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceSelection {
    service: Uuid,
    model: ModelResolution,
}

impl ServiceSelection {
    /// Returns the service the platform should open.
    pub fn service(&self) -> Uuid {
        self.service
    }

    /// Returns the model selected from the discovered service metadata.
    pub fn model(&self) -> &ModelResolution {
        &self.model
    }
}

/// Returns the public code of a model, such as `A3954` or `D1202C`.
pub fn model_code(model: DeviceModel) -> &'static str {
    let name: &'static str = model.into();
    name.strip_prefix("Soundcore").unwrap_or(name)
}

/// Returns the registered modular driver for a public model.
pub fn driver_for_model(model: DeviceModel) -> Option<ModelDriver> {
    registry::by_code(model_code(model))
}

/// Returns the public models backed by a registered modular driver, in catalog
/// order. `SoundcoreDevelopment` is not a supported product model.
pub fn available_models() -> Vec<DeviceModel> {
    DeviceModel::VARIANTS
        .iter()
        .copied()
        .filter(|model| driver_for_model(*model).is_some())
        .collect()
}

fn model_for_driver(driver: ModelDriver) -> Option<DeviceModel> {
    let code = driver.code();
    DeviceModel::VARIANTS
        .iter()
        .copied()
        .find(|model| model_code(*model) == code)
}

fn candidates_in_catalog_order(models: impl IntoIterator<Item = DeviceModel>) -> Vec<DeviceModel> {
    let wanted: HashSet<DeviceModel> = models.into_iter().collect();
    DeviceModel::VARIANTS
        .iter()
        .copied()
        .filter(|model| wanted.contains(model))
        .collect()
}

/// Whether the UUID has the Soundcore vendor RFCOMM prefix.
pub fn is_soundcore_vendor_service(service: Uuid) -> bool {
    service.as_u128() & SOUNDCORE_VENDOR_MASK == SOUNDCORE_VENDOR_UUID
}

/// Selects the RFCOMM service and the model hint carried by the service metadata.
///
/// The order matches the previous Rust, Desktop and Windows rules: the first
/// Soundcore vendor RFCOMM service in reported order wins, then the
/// serial-port fallback. Unlike the current Android client, the recorded
/// D1202 family is not moved ahead of another vendor service; that client is
/// not migrated in #489. The selected service's recorded UUID still selects
/// `D1202` or `D1202C`; both recorded family UUIDs reported together are
/// contradictory and stay [`ModelResolution::Ambiguous`] instead of silently
/// picking the first code.
pub fn select_service(services: &[Uuid]) -> ServiceSelection {
    let service = services
        .iter()
        .copied()
        .find(|&service| is_soundcore_vendor_service(service))
        .unwrap_or(SERIAL_PORT_UUID);

    let mut family: Vec<ModelDriver> = Vec::new();
    for &candidate in services {
        if let Some(driver) = registry::identify_service(&candidate.into_bytes())
            && !family.contains(&driver)
        {
            family.push(driver);
        }
    }

    let model = if family.len() > 1 {
        ModelResolution::Ambiguous {
            candidates: candidates_in_catalog_order(
                family.iter().filter_map(|driver| model_for_driver(*driver)),
            ),
        }
    } else {
        registry::identify_service(&service.into_bytes())
            .and_then(model_for_driver)
            .map_or(ModelResolution::Unknown, ModelResolution::Selected)
    };

    ServiceSelection { service, model }
}

struct ModelNames {
    full: String,
    aliases: Vec<String>,
}

fn normalize_name(name: &str) -> String {
    name.trim().to_lowercase()
}

fn strip_brand(normalized: &str) -> &str {
    normalized.strip_prefix("soundcore ").unwrap_or(normalized)
}

fn model_names(model: DeviceModel) -> ModelNames {
    let translated = model.translate();
    let full = normalize_name(&translated);
    let without_brand = strip_brand(&full).to_string();
    let mut aliases: Vec<String> = Vec::new();
    for part in without_brand.split('/') {
        let alias = part.trim();
        if !alias.is_empty() && !aliases.iter().any(|existing| existing == alias) {
            aliases.push(alias.to_string());
        }
    }
    if !without_brand.is_empty() && !aliases.iter().any(|existing| existing == &without_brand) {
        aliases.push(without_brand);
    }
    ModelNames { full, aliases }
}

fn model_exactly_matches(names: &ModelNames, normalized: &str, without_brand: &str) -> bool {
    names.full == normalized
        || names
            .aliases
            .iter()
            .any(|alias| alias == normalized || alias == without_brand)
}

fn model_contains_match(names: &ModelNames, normalized: &str) -> bool {
    names
        .aliases
        .iter()
        .any(|alias| !alias.is_empty() && normalized.contains(alias))
}

fn resolve_by_name(device_name: &str) -> ModelResolution {
    let normalized = normalize_name(device_name);
    let without_brand = strip_brand(&normalized).to_string();
    let models = available_models();
    let exact: Vec<DeviceModel> = models
        .iter()
        .copied()
        .filter(|model| {
            let names = model_names(*model);
            model_exactly_matches(&names, &normalized, &without_brand)
        })
        .collect();
    let candidates: Vec<DeviceModel> = if exact.is_empty() {
        models
            .iter()
            .copied()
            .filter(|model| {
                let names = model_names(*model);
                model_contains_match(&names, &normalized)
            })
            .collect()
    } else {
        exact
    };

    match candidates.as_slice() {
        [] => ModelResolution::Unknown,
        [model] => ModelResolution::Selected(*model),
        _ => ModelResolution::Ambiguous {
            candidates: candidates_in_catalog_order(candidates),
        },
    }
}

/// Whether the device name alone resolves to `model` under the shared name
/// resolution.
///
/// Exact catalog names and ` / ` product aliases win over substring matches,
/// and the result is the same resolution used by [`resolve_model`], so an
/// alias of another model never yields a second match. For example
/// `Soundcore R50i NC` resolves to A3959 and does not match A3949 even though
/// A3949 lists `R50i` as one of its aliases.
pub fn model_matches_name(model: DeviceModel, device_name: &str) -> bool {
    resolve_by_name(device_name) == ModelResolution::Selected(model)
}

/// Case-insensitive substring filter over the discovered device name.
///
/// This reproduces the previous libcosmic GUI search box
/// (`gui/src/add_device.rs`). The previous Desktop add dialog showed every
/// discovered device without a name filter; a Desktop caller keeps that
/// behavior by leaving `DiscoveryRequest::name_query` unset.
pub fn matches_name_query(device_name: &str, query: &str) -> bool {
    device_name.to_lowercase().contains(&query.to_lowercase())
}

/// Resolves the selected service and model together for one discovered device.
pub(super) fn resolve_parts(name: &str, services: &[Uuid]) -> (Uuid, ModelResolution) {
    let selection = select_service(services);
    let service = selection.service;
    let model = match selection.model {
        ModelResolution::Unknown => resolve_by_name(name),
        ModelResolution::Selected(model) => ModelResolution::Selected(model),
        ModelResolution::Ambiguous { candidates } => ModelResolution::Ambiguous { candidates },
    };
    (service, model)
}

/// Resolves the public model of a discovered device from its name and
/// discovered service UUIDs.
///
/// A selected recorded D1202 family service selects `D1202` or `D1202C`
/// regardless of the device name, matching the previous connection metadata
/// rule. Contradictory family UUIDs stay ambiguous even when the name matches
/// a model. Generic Soundcore vendor and serial-port services do not carry a
/// public code and fall back to name matching.
pub fn resolve_model(device_name: &str, services: &[Uuid]) -> ModelResolution {
    resolve_parts(device_name, services).1
}
