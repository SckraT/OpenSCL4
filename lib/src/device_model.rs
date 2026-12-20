//! Stable public model identifiers and catalog metadata for clients.
//!
//! The catalog is independent of the legacy protocol drivers. The compatibility
//! adapter that builds the old device registry lives in `devices::device_model`
//! and implements methods on this type.

use macaddr::MacAddr6;
use openscq30_i18n_macros::Translate;
use serde::{Deserialize, Serialize};
use strum::{AsRefStr, Display, EnumIter, EnumString, IntoStaticStr, VariantArray};

#[derive(
    Debug,
    PartialEq,
    Eq,
    Clone,
    Copy,
    Hash,
    VariantArray,
    AsRefStr,
    Display,
    EnumIter,
    IntoStaticStr,
    EnumString,
    Serialize,
    Deserialize,
    Translate,
)]
pub enum DeviceModel {
    SoundcoreA3004,
    SoundcoreA3005,
    SoundcoreA3027,
    SoundcoreA3028,
    SoundcoreA3029,
    SoundcoreA3030,
    SoundcoreA3031,
    SoundcoreA3033,
    SoundcoreA3035,
    SoundcoreA3040,
    SoundcoreA3062,
    SoundcoreA3116,
    SoundcoreA3330,
    SoundcoreA3388,
    SoundcoreA3876,
    SoundcoreA3909,
    SoundcoreA3926,
    SoundcoreA3930,
    SoundcoreA3931,
    SoundcoreA3933,
    SoundcoreA3936,
    SoundcoreA3944,
    SoundcoreA3945,
    SoundcoreA3951,
    SoundcoreA3952,
    SoundcoreA3953,
    SoundcoreA3939,
    SoundcoreA3935,
    SoundcoreA3954,
    SoundcoreA3955,
    SoundcoreA3957,
    SoundcoreA3959,
    SoundcoreA3968,
    SoundcoreA3947,
    SoundcoreA3948,
    SoundcoreA3949,
    SoundcoreD1101,
    SoundcoreD1202,
    SoundcoreD1202C,
    SoundcoreD1301,
    SoundcoreDevelopment,
}

impl DeviceModel {
    pub fn demo_mac_address(&self) -> MacAddr6 {
        let index = Self::VARIANTS
            .iter()
            .position(|variant| variant == self)
            .unwrap_or_default();
        let mac_address_bytes: [u8; 6] = (index as u64).to_be_bytes()[2..].try_into().unwrap();
        MacAddr6::from(mac_address_bytes)
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeMap, str::FromStr};

    use openscl4_models::{ModelDriver, registry};
    use openscq30_i18n::Translate;
    use strum::VariantArray;

    use super::*;

    /// The public variants in declaration order, as stored records and demo
    /// addresses depend on both the names and their positions.
    const MODEL_NAMES: [&str; 41] = [
        "SoundcoreA3004",
        "SoundcoreA3005",
        "SoundcoreA3027",
        "SoundcoreA3028",
        "SoundcoreA3029",
        "SoundcoreA3030",
        "SoundcoreA3031",
        "SoundcoreA3033",
        "SoundcoreA3035",
        "SoundcoreA3040",
        "SoundcoreA3062",
        "SoundcoreA3116",
        "SoundcoreA3330",
        "SoundcoreA3388",
        "SoundcoreA3876",
        "SoundcoreA3909",
        "SoundcoreA3926",
        "SoundcoreA3930",
        "SoundcoreA3931",
        "SoundcoreA3933",
        "SoundcoreA3936",
        "SoundcoreA3944",
        "SoundcoreA3945",
        "SoundcoreA3951",
        "SoundcoreA3952",
        "SoundcoreA3953",
        "SoundcoreA3939",
        "SoundcoreA3935",
        "SoundcoreA3954",
        "SoundcoreA3955",
        "SoundcoreA3957",
        "SoundcoreA3959",
        "SoundcoreA3968",
        "SoundcoreA3947",
        "SoundcoreA3948",
        "SoundcoreA3949",
        "SoundcoreD1101",
        "SoundcoreD1202",
        "SoundcoreD1202C",
        "SoundcoreD1301",
        "SoundcoreDevelopment",
    ];

    fn model_code(model: DeviceModel) -> &'static str {
        let name: &'static str = model.into();
        name.strip_prefix("Soundcore")
            .unwrap_or_else(|| panic!("{name} has no Soundcore prefix"))
    }

    /// Model variants kept out of the public catalog and README table.
    const NON_PUBLIC_MODEL_NAMES: &[&str] = &["SoundcoreDevelopment"];

    fn public_models() -> impl Iterator<Item = DeviceModel> {
        DeviceModel::VARIANTS.iter().copied().filter(|model| {
            let name: &'static str = (*model).into();
            !NON_PUBLIC_MODEL_NAMES.contains(&name)
        })
    }

    #[test]
    fn variants_keep_their_stored_identity_and_demo_address() {
        let names: Vec<&'static str> = DeviceModel::VARIANTS
            .iter()
            .map(|model| (*model).into())
            .collect();
        assert_eq!(names, MODEL_NAMES);

        for (index, model) in DeviceModel::VARIANTS.iter().enumerate() {
            let name = MODEL_NAMES[index];
            assert_eq!(model.to_string(), name);
            let as_ref: &str = model.as_ref();
            assert_eq!(as_ref, name);
            assert_eq!(DeviceModel::from_str(name).unwrap(), *model);
            let json = serde_json::to_string(model).unwrap();
            assert_eq!(json, format!("\"{name}\""));
            assert_eq!(serde_json::from_str::<DeviceModel>(&json).unwrap(), *model);
            assert_eq!(
                model.demo_mac_address(),
                MacAddr6::from([0, 0, 0, 0, 0, u8::try_from(index).unwrap()])
            );
        }
    }

    #[test]
    fn public_models_map_one_to_one_to_the_modular_registry() {
        let public: Vec<DeviceModel> = public_models().collect();
        assert_eq!(public.len(), 40);
        let codes: Vec<&'static str> = public.iter().map(|model| model_code(*model)).collect();
        let unique: std::collections::BTreeSet<&'static str> = codes.iter().copied().collect();
        assert_eq!(unique.len(), codes.len(), "duplicate public model code");
        let registry_codes: std::collections::BTreeSet<&'static str> = registry::DRIVERS
            .iter()
            .map(|driver| driver.code())
            .collect();
        assert_eq!(registry_codes.len(), codes.len(), "duplicate modular code");
        assert_eq!(unique, registry_codes);

        for model in public {
            let code = model_code(model);
            let driver =
                registry::by_code(code).unwrap_or_else(|| panic!("{model} has no modular driver"));
            assert_eq!(driver.code(), code, "{model} maps to another driver");
        }

        assert_eq!(model_code(DeviceModel::SoundcoreD1202), "D1202");
        assert_eq!(model_code(DeviceModel::SoundcoreD1202C), "D1202C");
        assert_ne!(DeviceModel::SoundcoreD1202, DeviceModel::SoundcoreD1202C);
        assert_eq!(registry::by_code("D1202"), Some(ModelDriver::D1202));
        assert_eq!(registry::by_code("D1202C"), Some(ModelDriver::D1202C));
        assert_eq!(model_code(DeviceModel::SoundcoreA3949), "A3949");
        assert_eq!(registry::by_code("A3949"), Some(ModelDriver::A3949));
    }

    #[test]
    fn every_public_model_has_a_localized_name() {
        let catalog: BTreeMap<&str, &str> = include_str!("../i18n/en/openscq30-lib.ftl")
            .lines()
            .filter_map(|line| line.split_once('='))
            .map(|(key, value)| (key.trim(), value.trim()))
            .collect();
        let mut names = std::collections::BTreeSet::new();
        for model in public_models() {
            let key = format!("soundcore-{}", model_code(model).to_lowercase());
            let expected = catalog
                .get(key.as_str())
                .unwrap_or_else(|| panic!("{key} is missing from the English catalog"));
            let translated = model.translate();
            assert_eq!(translated, *expected, "{model}");
            assert!(
                names.insert(translated),
                "duplicate localized name for {model}"
            );
        }
        assert_eq!(names.len(), 40);

        let development = DeviceModel::SoundcoreDevelopment.translate();
        assert_eq!(
            development, catalog["soundcore-development"],
            "SoundcoreDevelopment keeps its separate name"
        );
        assert!(!names.contains(&development));
    }

    #[test]
    fn development_is_not_a_supported_product_model() {
        assert_eq!(
            DeviceModel::SoundcoreDevelopment.to_string(),
            "SoundcoreDevelopment"
        );
        assert_eq!(
            DeviceModel::from_str("SoundcoreDevelopment").unwrap(),
            DeviceModel::SoundcoreDevelopment
        );
        assert_eq!(
            serde_json::from_str::<DeviceModel>("\"SoundcoreDevelopment\"").unwrap(),
            DeviceModel::SoundcoreDevelopment
        );
        assert!(registry::by_code("Development").is_none());
        assert!(!public_models().any(|model| model == DeviceModel::SoundcoreDevelopment));
        assert_eq!(public_models().count(), 40);
        assert_eq!(
            DeviceModel::SoundcoreDevelopment.demo_mac_address(),
            MacAddr6::from([0, 0, 0, 0, 0, 0x28])
        );
    }

    #[test]
    fn non_public_model_names_are_known_variants() {
        for name in NON_PUBLIC_MODEL_NAMES.iter().copied() {
            let model = DeviceModel::from_str(name).unwrap();
            assert!(
                !public_models().any(|public| public == model),
                "{name} leaked into the public model catalog"
            );
        }
    }
}
