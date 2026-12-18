#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::fs;

    use openscl4_profiles::{
        EqualizerProfile, PresetValue, ProfileKey, ProfileLibrary, ProfileSnapshot, ProfileStore,
        ProfileStoreError, QuickPreset, QuickPresetField,
    };

    #[test]
    fn reopens_profiles_and_presets_by_model_and_name() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("profiles.json");
        let store = ProfileStore::new(&path);
        assert_eq!(store.load().unwrap(), None);

        let snapshot = example_snapshot();
        store.replace(&snapshot).unwrap();

        let reopened = ProfileStore::new(path).load().unwrap().unwrap();
        assert_eq!(reopened, snapshot);
        assert_eq!(
            reopened
                .equalizer_profile("A3954", "В дороге")
                .unwrap()
                .volume_adjustments,
            [-120, 0, 135]
        );
        assert_eq!(
            reopened
                .equalizer_profile("A3062", "В дороге")
                .unwrap()
                .volume_adjustments,
            [0, 25]
        );
        let preset = reopened.quick_preset("A3954", "В дороге").unwrap();
        assert_eq!(preset.fields[0].value, PresetValue::String("normal".into()));
        assert!(!preset.fields[1].is_enabled);
    }

    #[test]
    fn validates_before_replacing_a_committed_snapshot() {
        let directory = tempfile::tempdir().unwrap();
        let store = ProfileStore::new(directory.path().join("profiles.json"));
        let original = example_snapshot();
        store.replace(&original).unwrap();

        let mut invalid = original.clone();
        invalid
            .quick_presets
            .push(original.quick_presets[0].clone());
        assert!(matches!(
            store.replace(&invalid),
            Err(ProfileStoreError::DuplicateKey)
        ));
        invalid.quick_presets.pop();
        invalid.quick_presets[0].fields[0].value = PresetValue::F32(f32::NAN);
        assert!(matches!(
            store.replace(&invalid),
            Err(ProfileStoreError::InvalidPresetField)
        ));
        assert_eq!(store.load().unwrap(), Some(original));

        store.replace(&ProfileSnapshot::default()).unwrap();
        assert_eq!(store.load().unwrap(), Some(ProfileSnapshot::default()));
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
    }

    #[test]
    fn failed_installation_keeps_existing_data_and_removes_the_temporary_file() {
        let directory = tempfile::tempdir().unwrap();
        let occupied = directory.path().join("profiles.json");
        fs::create_dir(&occupied).unwrap();
        fs::write(occupied.join("original"), b"existing data").unwrap();

        let store = ProfileStore::new(&occupied);
        assert!(matches!(
            store.replace(&example_snapshot()),
            Err(ProfileStoreError::Io(_))
        ));
        assert_eq!(
            fs::read(occupied.join("original")).unwrap(),
            b"existing data"
        );
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
    }

    #[test]
    fn distinguishes_invalid_data_from_an_unsupported_schema_version() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("profiles.json");
        let store = ProfileStore::new(&path);

        fs::write(&path, b"{").unwrap();
        assert!(matches!(store.load(), Err(ProfileStoreError::Json(_))));
        fs::write(
            &path,
            br#"{"schema_version":7,"snapshot":{"nextFormat":true}}"#,
        )
        .unwrap();
        assert!(matches!(
            store.load(),
            Err(ProfileStoreError::UnsupportedVersion(7))
        ));
    }

    #[test]
    fn deletion_markers_round_trip_and_a_live_record_clears_its_marker() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("profiles.json");
        let store = ProfileStore::new(&path);
        let key = ProfileKey {
            model: "A3954".into(),
            name: "В дороге".into(),
        };
        let library = ProfileLibrary {
            snapshot: example_snapshot(),
            deleted_equalizer_profiles: vec![key.clone()],
            deleted_quick_presets: vec![key.clone()],
        };
        // The live snapshot carries both keys, so the markers are not kept next to them.
        store.replace_library(&library).unwrap();
        let stored = store.load_library().unwrap().unwrap();
        assert!(stored.deleted_equalizer_profiles.is_empty());
        assert!(stored.deleted_quick_presets.is_empty());

        let mut snapshot = example_snapshot();
        snapshot.equalizer_profiles.clear();
        snapshot.quick_presets.clear();
        let library = ProfileLibrary {
            snapshot,
            deleted_equalizer_profiles: vec![key.clone()],
            deleted_quick_presets: vec![key.clone()],
        };
        store.replace_library(&library).unwrap();
        let reopened = ProfileStore::new(&path).load_library().unwrap().unwrap();
        assert_eq!(reopened.deleted_equalizer_profiles, vec![key.clone()]);
        assert_eq!(reopened.deleted_quick_presets, vec![key.clone()]);

        // Saving a live profile again drops only its own deletion marker.
        let mut with_profile = reopened.snapshot.clone();
        with_profile.equalizer_profiles.push(EqualizerProfile {
            key: ProfileKey {
                model: "A3954".into(),
                name: "В дороге".into(),
            },
            volume_adjustments: vec![10],
        });
        store.replace(&with_profile).unwrap();
        let after = store.load_library().unwrap().unwrap();
        assert!(after.deleted_equalizer_profiles.is_empty());
        assert_eq!(
            after.deleted_quick_presets,
            vec![key],
            "a plain replace keeps deletion markers for keys the snapshot does not bring back"
        );
        assert_eq!(
            after
                .snapshot
                .equalizer_profile("A3954", "В дороге")
                .unwrap()
                .volume_adjustments,
            vec![10]
        );
    }

    #[test]
    fn a_store_written_before_deletion_markers_existed_still_loads() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("profiles.json");
        let snapshot = example_snapshot();
        let legacy = serde_json::json!({
            "schema_version": 1,
            "snapshot": snapshot,
        });
        fs::write(&path, serde_json::to_vec(&legacy).unwrap()).unwrap();
        let store = ProfileStore::new(&path);
        assert_eq!(store.load().unwrap(), Some(snapshot));
        let library = store.load_library().unwrap().unwrap();
        assert!(library.deleted_equalizer_profiles.is_empty());
        assert!(library.deleted_quick_presets.is_empty());
    }

    #[test]
    fn replacing_an_unreadable_or_unsupported_store_reports_the_cause_and_keeps_the_file() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("profiles.json");
        let store = ProfileStore::new(&path);

        fs::write(&path, b"{").unwrap();
        assert!(matches!(
            store.replace(&example_snapshot()),
            Err(ProfileStoreError::Json(_))
        ));
        assert_eq!(
            fs::read(&path).unwrap(),
            b"{",
            "a corrupt store is never overwritten"
        );

        let newer = br#"{"schema_version":7,"snapshot":{"equalizerProfiles":[],"quickPresets":[]},"deleted_quick_presets":[{"model":"A3954","name":"Trip"}]}"#;
        fs::write(&path, newer).unwrap();
        assert!(matches!(
            store.replace(&example_snapshot()),
            Err(ProfileStoreError::UnsupportedVersion(7))
        ));
        assert_eq!(
            fs::read(&path).unwrap(),
            newer.as_slice(),
            "a newer store keeps its file and deletion markers"
        );

        let mut invalid = example_snapshot();
        invalid.equalizer_profiles[0].key.model.clear();
        fs::write(
            &path,
            serde_json::to_vec(&serde_json::json!({
                "schema_version": 1,
                "snapshot": example_snapshot(),
            }))
            .unwrap(),
        )
        .unwrap();
        let valid = fs::read(&path).unwrap();
        let error = store
            .replace(&invalid)
            .expect_err("an invalid snapshot is refused");
        assert!(
            matches!(error, ProfileStoreError::MissingModel),
            "unexpected error: {error:?}"
        );
        assert_eq!(fs::read(&path).unwrap(), valid);
    }

    /// A snapshot with a second quick preset of the same model.
    fn two_preset_snapshot() -> ProfileSnapshot {
        let mut snapshot = example_snapshot();
        snapshot.quick_presets.push(QuickPreset {
            key: ProfileKey {
                model: "A3954".into(),
                name: "Ночной".into(),
            },
            fields: vec![QuickPresetField {
                setting_id: "ambientSoundMode".into(),
                value: PresetValue::String("transparency".into()),
                is_enabled: true,
            }],
        });
        snapshot
    }

    fn key(model: &str, name: &str) -> ProfileKey {
        ProfileKey {
            model: model.into(),
            name: name.into(),
        }
    }

    fn revision_of(store: &ProfileStore, model: &str, name: &str) -> u64 {
        store
            .load_versioned_library()
            .unwrap()
            .expect("the store exists")
            .quick_preset_revision(&key(model, name))
            .expect("a stored record carries a version")
    }

    #[test]
    fn a_stored_preset_keeps_its_version_while_it_is_unchanged() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("profiles.json");
        let store = ProfileStore::new(&path);
        store.replace(&two_preset_snapshot()).unwrap();
        let first = revision_of(&store, "A3954", "В дороге");
        let second = revision_of(&store, "A3954", "Ночной");

        // A write that changes nothing keeps every version, so a request formed
        // from a record that was saved again unchanged stays valid.
        store.replace(&two_preset_snapshot()).unwrap();
        assert_eq!(revision_of(&store, "A3954", "В дороге"), first);
        assert_eq!(revision_of(&store, "A3954", "Ночной"), second);

        // Reopening the committed file reports the same versions.
        let reopened = ProfileStore::new(&path).load_versioned_library().unwrap();
        assert_eq!(reopened, store.load_versioned_library().unwrap());
    }

    #[test]
    fn editing_one_preset_bumps_only_that_record() {
        let directory = tempfile::tempdir().unwrap();
        let store = ProfileStore::new(directory.path().join("profiles.json"));
        store.replace(&two_preset_snapshot()).unwrap();
        let first = revision_of(&store, "A3954", "В дороге");
        let second = revision_of(&store, "A3954", "Ночной");

        let mut edited = two_preset_snapshot();
        edited.quick_presets[0].fields[0].is_enabled = false;
        store.replace(&edited).unwrap();

        assert!(revision_of(&store, "A3954", "В дороге") > first);
        assert_eq!(
            revision_of(&store, "A3954", "Ночной"),
            second,
            "editing one record leaves the version of another record alone"
        );
    }

    #[test]
    fn a_preset_created_again_under_the_same_name_never_reuses_an_earlier_version() {
        let directory = tempfile::tempdir().unwrap();
        let store = ProfileStore::new(directory.path().join("profiles.json"));
        store.replace(&two_preset_snapshot()).unwrap();
        let first = revision_of(&store, "A3954", "В дороге");

        let mut deleted = two_preset_snapshot();
        deleted
            .quick_presets
            .retain(|preset| preset.key.name != "В дороге");
        store.replace(&deleted).unwrap();
        assert!(
            store
                .load_versioned_library()
                .unwrap()
                .unwrap()
                .quick_preset_revision(&key("A3954", "В дороге"))
                .is_none(),
            "a deleted record carries no version"
        );

        // The record comes back with exactly the content it had before.
        store.replace(&two_preset_snapshot()).unwrap();
        assert!(
            revision_of(&store, "A3954", "В дороге") > first,
            "a record created again receives a version the earlier record never had"
        );
    }

    #[test]
    fn an_edit_that_returns_to_earlier_content_still_bumps_the_version() {
        let directory = tempfile::tempdir().unwrap();
        let store = ProfileStore::new(directory.path().join("profiles.json"));
        let original = two_preset_snapshot();
        let mut edited = original.clone();
        edited.quick_presets[0].fields[0].is_enabled = false;

        store.replace(&original).unwrap();
        let first = revision_of(&store, "A3954", "В дороге");
        store.replace(&edited).unwrap();
        let second = revision_of(&store, "A3954", "В дороге");
        store.replace(&original).unwrap();
        let third = revision_of(&store, "A3954", "В дороге");

        assert!(second > first);
        assert!(
            third > second,
            "returning to earlier content is still a new version of the record"
        );
    }

    #[test]
    fn a_store_written_before_record_versions_still_loads_and_keeps_its_records() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("profiles.json");
        let snapshot = two_preset_snapshot();
        fs::write(
            &path,
            serde_json::to_vec(&serde_json::json!({
                "schema_version": 1,
                "snapshot": snapshot,
            }))
            .unwrap(),
        )
        .unwrap();
        let store = ProfileStore::new(&path);

        let versioned = store.load_versioned_library().unwrap().unwrap();
        assert_eq!(versioned.library.snapshot, snapshot, "no record is lost");
        assert_eq!(versioned.revision_clock, 0);
        assert_eq!(revision_of(&store, "A3954", "В дороге"), 0);
        assert_eq!(revision_of(&store, "A3954", "Ночной"), 0);

        // The next committed change publishes the current schema and keeps the
        // version of the record that did not change.
        let mut edited = snapshot.clone();
        edited.quick_presets[0].fields[0].is_enabled = false;
        store.replace(&edited).unwrap();
        assert_eq!(revision_of(&store, "A3954", "Ночной"), 0);
        assert!(revision_of(&store, "A3954", "В дороге") > 0);
        assert_eq!(store.load().unwrap().unwrap(), edited);
    }

    #[test]
    fn a_failed_replacement_keeps_the_committed_versions() {
        let directory = tempfile::tempdir().unwrap();
        let store = ProfileStore::new(directory.path().join("profiles.json"));
        store.replace(&two_preset_snapshot()).unwrap();
        let committed = store.load_versioned_library().unwrap();

        let mut invalid = two_preset_snapshot();
        invalid.quick_presets[0].fields[0].value = PresetValue::F32(f32::NAN);
        assert!(matches!(
            store.replace(&invalid),
            Err(ProfileStoreError::InvalidPresetField)
        ));

        assert_eq!(
            store.load_versioned_library().unwrap(),
            committed,
            "a refused replacement keeps the committed records and their versions"
        );
    }

    fn example_snapshot() -> ProfileSnapshot {
        ProfileSnapshot {
            equalizer_profiles: vec![
                EqualizerProfile {
                    key: ProfileKey {
                        model: "A3954".into(),
                        name: "В дороге".into(),
                    },
                    volume_adjustments: vec![-120, 0, 135],
                },
                EqualizerProfile {
                    key: ProfileKey {
                        model: "A3062".into(),
                        name: "В дороге".into(),
                    },
                    volume_adjustments: vec![0, 25],
                },
            ],
            quick_presets: vec![QuickPreset {
                key: ProfileKey {
                    model: "A3954".into(),
                    name: "В дороге".into(),
                },
                fields: vec![
                    QuickPresetField {
                        setting_id: "ambientSoundMode".into(),
                        value: PresetValue::String("normal".into()),
                        is_enabled: true,
                    },
                    QuickPresetField {
                        setting_id: "ambientSoundMode".into(),
                        value: PresetValue::String("transparency".into()),
                        is_enabled: false,
                    },
                ],
            }],
        }
    }
}
