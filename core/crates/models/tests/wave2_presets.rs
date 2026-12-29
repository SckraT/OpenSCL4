#![forbid(unsafe_code)]

//! The wave-2 factory preset tables of the modular core.
//!
//! The frozen snapshot covers the complete model registry. The family tests
//! below also document where similarly named presets intentionally differ.

#[path = "fixtures/factory_presets.rs"]
mod snapshot;

#[cfg(test)]
mod tests {
    use openscl4_models::{
        EQUALIZER_BANDS, EqualizerSetting, FactoryPreset, LEGACY_PRESET_NAMES, ModelDriver,
        a3909_preset_setting, factory_presets, registry,
    };

    use super::snapshot;

    fn assert_snapshot(model: ModelDriver, actual: Option<&[FactoryPreset]>) {
        let (_, expected) = snapshot::TABLES
            .iter()
            .find(|(models, _)| models.contains(&model))
            .unwrap_or_else(|| panic!("missing snapshot for {model:?}"));
        let Some(expected) = *expected else {
            assert!(actual.is_none(), "{model:?} unexpected factory table");
            return;
        };
        let actual = actual.unwrap_or_else(|| panic!("{model:?} missing factory table"));
        assert_eq!(actual.len(), expected.len(), "{model:?} entry count");
        for (index, (entry, &(id, name, gains))) in actual.iter().zip(expected).enumerate() {
            assert_eq!(entry.id, id, "{model:?} ID at index {index}");
            assert_eq!(entry.name, name, "{model:?} name at index {index}");
            assert_eq!(entry.volume_adjustments, gains, "{model:?} {name} gains");
        }
    }

    #[test]
    fn every_registered_model_matches_the_frozen_snapshot() {
        let mut remaining = registry::DRIVERS.to_vec();
        assert_eq!(40, remaining.len());
        for &(models, _) in snapshot::TABLES {
            for &model in models {
                let index = remaining
                    .iter()
                    .position(|&m| m == model)
                    .unwrap_or_else(|| panic!("duplicate or unknown model {model:?}"));
                remaining.swap_remove(index);
                assert_snapshot(model, factory_presets(model));
            }
        }
        assert!(remaining.is_empty(), "missing snapshots for {remaining:?}");
    }

    #[test]
    #[should_panic(expected = "A3004 Rock gains")]
    fn snapshot_detects_one_changed_coefficient() {
        let mut presets = table(ModelDriver::A3004);
        presets
            .iter_mut()
            .find(|p| p.id == 17)
            .expect("Rock")
            .volume_adjustments[6] += 1;
        assert_snapshot(ModelDriver::A3004, Some(&presets));
    }

    #[test]
    #[should_panic(expected = "A3954 ID at index 0")]
    fn snapshot_detects_reordered_entries() {
        let mut presets = table(ModelDriver::A3954);
        presets.swap(0, 1);
        assert_snapshot(ModelDriver::A3954, Some(&presets));
    }

    fn table(model: ModelDriver) -> Vec<FactoryPreset> {
        factory_presets(model)
            .unwrap_or_else(|| panic!("{model:?} has a legacy factory table"))
            .to_vec()
    }

    fn names(presets: &[FactoryPreset]) -> Vec<&'static str> {
        presets.iter().map(|preset| preset.name).collect()
    }

    fn preset<'a>(presets: &'a [FactoryPreset], name: &str) -> &'a FactoryPreset {
        presets
            .iter()
            .find(|preset| preset.name == name)
            .unwrap_or_else(|| panic!("the table names {name}"))
    }

    #[test]
    fn every_driver_but_the_sleep_a30_has_the_legacy_factory_table() {
        let mut with_table = 0;
        for model in registry::DRIVERS {
            if model == ModelDriver::D1301 {
                assert!(
                    factory_presets(model).is_none(),
                    "the Sleep A30 registration has no factory table"
                );
                continue;
            }
            with_table += 1;
            let presets = table(model);
            assert!(!presets.is_empty(), "{model:?} has an empty table");
            let mut ids = presets.iter().map(|preset| preset.id).collect::<Vec<_>>();
            ids.sort_unstable();
            ids.dedup();
            assert_eq!(
                presets.len(),
                ids.len(),
                "{model:?} repeats a preset identifier"
            );
            for preset in &presets {
                assert!(!preset.name.is_empty(), "{model:?} has an unnamed preset");
            }
        }
        assert_eq!(
            39, with_table,
            "the 39 legacy registrations that name a factory table"
        );
    }

    /// The common table: the `A3004`, `A3027`/`A3030`, `A3028`/`A3029`, `A3031`,
    /// `A3033`, `A3926`, `A3930`, `A3931`/`A3935`, `A3933`/`A3939`, `A3945` and
    /// `A3951`.
    #[test]
    fn the_common_family_shares_the_common_settings_table() {
        let common = table(ModelDriver::A3004);
        assert_eq!(22, common.len());
        assert_eq!(names(&common), LEGACY_PRESET_NAMES.to_vec());
        assert_eq!(0, common[0].id);
        assert_eq!(21, common[21].id);
        assert_eq!("TrebleReducer", common[21].name);
        // The common table's `Rock` keeps the shallow bands 6/7 of the legacy table.
        assert_eq!(
            [30, 20, -10, -10, 10, 30, 30, 30, 0, -120],
            preset(&common, "Rock").volume_adjustments
        );
        for model in [
            ModelDriver::A3027,
            ModelDriver::A3030,
            ModelDriver::A3028,
            ModelDriver::A3029,
            ModelDriver::A3031,
            ModelDriver::A3033,
            ModelDriver::A3926,
            ModelDriver::A3930,
            ModelDriver::A3931,
            ModelDriver::A3935,
            ModelDriver::A3933,
            ModelDriver::A3939,
            ModelDriver::A3945,
            ModelDriver::A3951,
        ] {
            assert_eq!(common, table(model), "{model:?} shares the common table");
        }
    }

    /// The type-2 table: the `A3388`, `A3936`, `A3947`, `A3948`, `A3953`, `A3954`,
    /// `A3955`, `A3957`, `A3959`, `A3968`, `D1202` and `D1202C`.
    #[test]
    fn the_type_two_family_shares_the_type_two_table() {
        let type_two = table(ModelDriver::A3954);
        assert_eq!(22, type_two.len());
        assert_eq!(names(&type_two), LEGACY_PRESET_NAMES.to_vec());
        assert_eq!(
            [30, 20, -10, -10, 10, 30, 40, 50, 0, -120],
            preset(&type_two, "Rock").volume_adjustments,
            "the type-2 table's Rock raises bands 6/7"
        );
        assert_eq!(type_two, table(ModelDriver::A3949));
        assert_eq!(type_two, table(ModelDriver::A3388));
        assert_eq!(type_two, table(ModelDriver::A3936));
        assert_eq!(type_two, table(ModelDriver::A3948));
        assert_eq!(type_two, table(ModelDriver::A3953));
        assert_eq!(type_two, table(ModelDriver::A3957));
        assert_eq!(type_two, table(ModelDriver::A3959));
        assert_eq!(type_two, table(ModelDriver::A3968));
        assert_eq!(type_two, table(ModelDriver::A3947));
        assert_eq!(type_two, table(ModelDriver::A3955));
        assert_eq!(type_two, table(ModelDriver::D1202));
        assert_eq!(type_two, table(ModelDriver::D1202C));
    }

    #[test]
    fn the_q11i_family_replaces_the_standard_bass_booster() {
        let q11i = table(ModelDriver::A3005);
        assert_eq!(22, q11i.len());
        assert!(
            !q11i
                .iter()
                .any(|preset| preset.name == "BassBooster" && preset.id == 2),
            "the standard `BassBooster` id is absent"
        );
        let bass_booster = preset(&q11i, "BassBooster");
        assert_eq!(0x7e7e, bass_booster.id);
        assert_eq!(
            [40, 30, 10, 0, 0, 0, 0, 0, 0, -120],
            bass_booster.volume_adjustments
        );
        assert_eq!(q11i, table(ModelDriver::A3035), "the Life A2 NC shares it");
        assert_eq!(
            q11i,
            table(ModelDriver::A3062),
            "the C50i repeats the same twenty-two entries"
        );

        let space_a40 = table(ModelDriver::A3040);
        assert_eq!(21, space_a40.len());
        assert!(
            !space_a40.iter().any(|preset| preset.name == "BassBooster"),
            "the Space A40 table has no `BassBooster` at all"
        );
        assert_eq!(
            q11i.iter()
                .filter(|preset| preset.id != 0x7e7e)
                .copied()
                .collect::<Vec<_>>(),
            space_a40
        );
    }

    #[test]
    fn the_special_tables_keep_their_own_entries() {
        let c30i = table(ModelDriver::A3330);
        assert_eq!(
            vec!["SoundcoreSignature"],
            names(&c30i),
            "the C30i confirms one factory preset"
        );

        let a3876 = table(ModelDriver::A3876);
        assert_eq!(22, a3876.len());
        assert_eq!(
            [53, -21, -9, -16, 12, -39, -32, 2, 0, -120],
            preset(&a3876, "Balanced").volume_adjustments
        );
        assert_eq!(30, preset(&a3876, "VolumeBooster").id);

        let a3944 = table(ModelDriver::A3944);
        assert_eq!(22, a3944.len());
        assert_eq!(
            [50, 50, 30, 10, 10, 20, -10, -20, 0, -120],
            preset(&a3944, "BassBooster").volume_adjustments
        );
        assert_eq!(
            [30, 20, -10, -10, 10, 30, 40, 50, 0, -120],
            preset(&a3944, "Rock").volume_adjustments
        );

        let a3952 = table(ModelDriver::A3952);
        assert_eq!(22, a3952.len());
        assert_eq!(
            [30, -10, 0, 0, 20, 10, 10, -10, 0, -120],
            preset(&a3952, "Acoustic").volume_adjustments
        );
        assert_eq!(
            [0, 0, 0, -30, -10, -40, -30, -60, 0, -120],
            preset(&a3952, "Piano").volume_adjustments
        );

        let d1101 = table(ModelDriver::D1101);
        assert_eq!(
            vec![
                "SoundcoreSignature",
                "BassBooster",
                "Classical",
                "Podcast",
                "TrebleBooster",
                "VolumeBooster",
            ],
            names(&d1101)
        );
        assert_eq!(
            [20, 30, 40, 50, 60, 60, 50, 40, 0, -120],
            preset(&d1101, "VolumeBooster").volume_adjustments
        );
    }

    #[test]
    fn the_models_with_their_own_modules_keep_their_tables() {
        let a3116 = table(ModelDriver::A3116);
        assert_eq!(
            vec!["BassUp", "BassOff", "Voice", "Heavy", "Classic", "Original"],
            names(&a3116)
        );
        assert!(
            a3116
                .iter()
                .all(|preset| preset.volume_adjustments == [0; EQUALIZER_BANDS]),
            "the Motion+ presets rewrite the flat nine-band curve"
        );

        let a3949 = table(ModelDriver::A3949);
        assert_eq!(22, a3949.len());
        assert_eq!("SoundcoreSignature", a3949[0].name);
        assert_eq!("TrebleReducer", a3949[21].name);
    }

    /// The `A3909` legacy module names its presets with the shared legacy
    /// identifiers and stores eight whole-decibel bands; the core keeps the same
    /// names and rebuilds the curve in tenths of a decibel on the shared ten-band
    /// shape. The test pins that the named table and the driver's own
    /// [`a3909_preset_setting`] table are the same data, not two drifting copies.
    #[test]
    fn the_a3909_named_table_is_the_driver_table() {
        let a3909 = table(ModelDriver::A3909);
        assert_eq!(22, a3909.len());
        assert_eq!(names(&a3909), LEGACY_PRESET_NAMES.to_vec());
        assert_eq!(
            [40, 10, 20, 20, 40, 40, 40, 20, 0, 0],
            preset(&a3909, "Acoustic").volume_adjustments,
            "the driver's eight-band whole-decibel curve is kept in tenths and zero-padded"
        );
        for (id, expected) in a3909.iter().enumerate() {
            let id = u16::try_from(id).expect("the legacy table has 22 entries");
            assert_eq!(
                Some(EqualizerSetting {
                    preset_id: id,
                    volume_adjustments: expected.volume_adjustments,
                }),
                a3909_preset_setting(id),
                "the named entry and the driver table are the same preset"
            );
        }
    }

    #[test]
    fn every_curve_stays_inside_the_shared_equalizer_scale() {
        for model in registry::DRIVERS {
            let Some(presets) = factory_presets(model) else {
                continue;
            };
            for preset in presets {
                for gain in preset.volume_adjustments {
                    assert!(
                        (-120..=134).contains(&gain),
                        "{model:?} {} has an out-of-scale band {gain}",
                        preset.name
                    );
                }
            }
        }
    }
}
