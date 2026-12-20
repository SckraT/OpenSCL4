#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::{fs, sync::mpsc, thread, time::Duration};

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

    fn quick_preset(model: &str, name: &str, enabled: bool) -> QuickPreset {
        QuickPreset {
            key: key(model, name),
            fields: vec![QuickPresetField {
                setting_id: "ambientSoundMode".into(),
                value: PresetValue::String("normal".into()),
                is_enabled: enabled,
            }],
        }
    }

    fn preset_names(store: &ProfileStore) -> Vec<String> {
        let mut names = store
            .load()
            .unwrap()
            .unwrap()
            .quick_presets
            .into_iter()
            .map(|preset| preset.key.name)
            .collect::<Vec<_>>();
        names.sort();
        names
    }

    #[test]
    fn parallel_updates_of_two_records_keep_both_commits() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("profiles.json");
        let first_store = ProfileStore::new(&path);
        first_store.replace(&ProfileSnapshot::default()).unwrap();
        // Another spelling of the same path still names one file to the lock registry.
        let second_store = ProfileStore::new(directory.path().join(".").join("profiles.json"));

        // The first transaction holds the store lock and waits for the second transaction to enter its
        // own closure. With the lock in place the second thread cannot enter before the first one
        // commits, so the wait ends by its bound and the assertion inside the second closure proves it
        // read the committed record. Without the lock the second thread enters while the first one is
        // still waiting, reads a library the first one has not published and fails that assertion.
        let (first_entered_sender, first_entered_receiver) = mpsc::channel();
        let (second_entered_sender, second_entered_receiver) = mpsc::channel();
        let first = thread::spawn(move || {
            first_store
                .update_library(|current| {
                    let mut library = current
                        .map(|versioned| versioned.library.clone())
                        .unwrap_or_default();
                    first_entered_sender.send(()).unwrap();
                    // The bound only keeps the transaction from waiting forever; no assertion depends
                    // on it.
                    let _ = second_entered_receiver.recv_timeout(Duration::from_secs(5));
                    library
                        .snapshot
                        .quick_presets
                        .push(quick_preset("A3954", "Первый", true));
                    Some(library)
                })
                .unwrap();
        });
        first_entered_receiver
            .recv_timeout(Duration::from_secs(5))
            .expect("the first update holds the store transaction");

        let second = thread::spawn(move || {
            second_store
                .update_library(|current| {
                    let mut library = current
                        .map(|versioned| versioned.library.clone())
                        .unwrap_or_default();
                    assert!(
                        library
                            .snapshot
                            .quick_presets
                            .iter()
                            .any(|preset| preset.key == key("A3954", "Первый")),
                        "the second transaction reads the record committed by the first"
                    );
                    let _ = second_entered_sender.send(());
                    library
                        .snapshot
                        .quick_presets
                        .push(quick_preset("A3954", "Второй", true));
                    Some(library)
                })
                .unwrap();
        });
        first.join().unwrap();
        second.join().unwrap();

        let reopened = ProfileStore::new(&path);
        assert_eq!(preset_names(&reopened), vec!["Второй", "Первый"]);
    }

    #[test]
    fn two_stores_editing_one_record_serialize_without_losing_an_edit() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("profiles.json");
        let first_store = ProfileStore::new(&path);
        first_store
            .replace(&ProfileSnapshot {
                equalizer_profiles: Vec::new(),
                quick_presets: vec![quick_preset("A3954", "В дороге", false)],
            })
            .unwrap();
        let initial = ProfileStore::new(&path)
            .load_versioned_library()
            .unwrap()
            .unwrap();
        let record_key = key("A3954", "В дороге");
        let initial_revision = initial.quick_preset_revision(&record_key).unwrap();
        let initial_clock = initial.revision_clock;

        let second_store = ProfileStore::new(&path);
        // The first transaction holds the store lock and waits for the second transaction to enter its
        // own closure, so a store without the lock lets the second thread read the record before the
        // first edit is published and fails the assertion inside that closure.
        let (first_entered_sender, first_entered_receiver) = mpsc::channel();
        let (second_entered_sender, second_entered_receiver) = mpsc::channel();
        let first = thread::spawn(move || {
            first_store
                .update_library(|current| {
                    let mut library = current
                        .map(|versioned| versioned.library.clone())
                        .unwrap_or_default();
                    let preset = library
                        .snapshot
                        .quick_presets
                        .iter_mut()
                        .find(|preset| preset.key == key("A3954", "В дороге"))
                        .unwrap();
                    first_entered_sender.send(()).unwrap();
                    // The bound only keeps the transaction from waiting forever; no assertion depends
                    // on it.
                    let _ = second_entered_receiver.recv_timeout(Duration::from_secs(5));
                    preset.fields.push(QuickPresetField {
                        setting_id: "wearingDetection".into(),
                        value: PresetValue::Bool(true),
                        is_enabled: true,
                    });
                    Some(library)
                })
                .unwrap();
        });
        first_entered_receiver
            .recv_timeout(Duration::from_secs(5))
            .unwrap();

        let second = thread::spawn(move || {
            second_store
                .update_library(|current| {
                    let mut library = current
                        .map(|versioned| versioned.library.clone())
                        .unwrap_or_default();
                    let preset = library
                        .snapshot
                        .quick_presets
                        .iter_mut()
                        .find(|preset| preset.key == key("A3954", "В дороге"))
                        .unwrap();
                    assert!(
                        preset
                            .fields
                            .iter()
                            .any(|field| field.setting_id == "wearingDetection"),
                        "the second transaction reads the edit committed by the first"
                    );
                    let _ = second_entered_sender.send(());
                    preset.fields.push(QuickPresetField {
                        setting_id: "ldac".into(),
                        value: PresetValue::Bool(false),
                        is_enabled: true,
                    });
                    Some(library)
                })
                .unwrap();
        });
        first.join().unwrap();
        second.join().unwrap();

        let reopened = ProfileStore::new(&path);
        let versioned = reopened.load_versioned_library().unwrap().unwrap();
        let preset = versioned
            .library
            .snapshot
            .quick_preset("A3954", "В дороге")
            .unwrap();
        assert_eq!(
            preset.fields.len(),
            3,
            "both edits reach the committed record"
        );
        assert!(
            preset
                .fields
                .iter()
                .any(|field| field.setting_id == "wearingDetection")
        );
        assert!(preset.fields.iter().any(|field| field.setting_id == "ldac"));
        let final_revision = versioned.quick_preset_revision(&record_key).unwrap();
        assert!(final_revision >= initial_revision + 2);
        assert_eq!(versioned.revision_clock, final_revision);
        assert!(
            versioned.revision_clock > initial_clock,
            "the revision clock advances monotonically"
        );
    }

    #[test]
    fn an_update_that_returns_none_leaves_the_store_untouched() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("profiles.json");
        let store = ProfileStore::new(&path);
        store
            .update_library(|current| {
                assert!(current.is_none());
                None
            })
            .unwrap();
        assert!(!path.exists(), "returning None creates no store file");

        store
            .replace(&ProfileSnapshot {
                equalizer_profiles: Vec::new(),
                quick_presets: vec![quick_preset("A3954", "Первый", true)],
            })
            .unwrap();
        let before = fs::read(&path).unwrap();
        store
            .update_library(|current| {
                assert_eq!(
                    current
                        .expect("the store exists")
                        .library
                        .snapshot
                        .quick_presets
                        .len(),
                    1
                );
                None
            })
            .unwrap();
        assert_eq!(
            fs::read(&path).unwrap(),
            before,
            "returning None leaves the committed bytes untouched"
        );
    }

    #[test]
    fn a_failed_publication_keeps_committed_data_and_releases_the_lock() {
        let directory = tempfile::tempdir().unwrap();
        let missing_parent = directory.path().join("missing");
        let path = missing_parent.join("profiles.json");
        let store = ProfileStore::new(&path);
        let mut saw_missing = false;
        let error = store
            .update_library(|current| {
                saw_missing = current.is_none();
                let mut library = current
                    .map(|versioned| versioned.library.clone())
                    .unwrap_or_default();
                library
                    .snapshot
                    .quick_presets
                    .push(quick_preset("A3954", "Запись", true));
                Some(library)
            })
            .expect_err("publishing into a missing directory fails");
        assert!(matches!(error, ProfileStoreError::Io(_)));
        assert!(saw_missing);
        assert!(!path.exists());

        fs::create_dir(&missing_parent).unwrap();
        store
            .update_library(|current| {
                assert!(
                    current.is_none(),
                    "a failed publication leaves no partial store"
                );
                let mut library = ProfileLibrary::default();
                library
                    .snapshot
                    .quick_presets
                    .push(quick_preset("A3954", "Запись", true));
                Some(library)
            })
            .unwrap();
        assert_eq!(preset_names(&store), vec!["Запись"]);

        let before = fs::read(&path).unwrap();
        let error = store
            .update_library(|current| {
                let mut library = current.unwrap().library.clone();
                let duplicate = library.snapshot.quick_presets[0].clone();
                library.snapshot.quick_presets.push(duplicate);
                Some(library)
            })
            .expect_err("an invalid library is refused");
        assert!(matches!(error, ProfileStoreError::DuplicateKey));
        assert_eq!(
            fs::read(&path).unwrap(),
            before,
            "a refused update keeps the committed store"
        );
    }

    #[test]
    fn updates_preserve_deletion_markers_and_keep_revisions_monotonic() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("profiles.json");
        let store = ProfileStore::new(&path);
        let first_key = key("A3954", "Первый");
        let second_key = key("A3954", "Второй");
        let profile_key = key("A3954", "Кривая");
        store
            .replace(&ProfileSnapshot {
                equalizer_profiles: vec![EqualizerProfile {
                    key: profile_key.clone(),
                    volume_adjustments: vec![1],
                }],
                quick_presets: vec![
                    quick_preset("A3954", "Первый", true),
                    quick_preset("A3954", "Второй", true),
                ],
            })
            .unwrap();
        let initial = store.load_versioned_library().unwrap().unwrap();
        let first_initial = initial.quick_preset_revision(&first_key).unwrap();
        let second_initial = initial.quick_preset_revision(&second_key).unwrap();
        let initial_clock = initial.revision_clock;

        // Delete one preset and one equalizer profile, recording both markers.
        store
            .update_library(|current| {
                let mut library = current?.library.clone();
                library
                    .snapshot
                    .quick_presets
                    .retain(|preset| preset.key != first_key);
                library.deleted_quick_presets.push(first_key.clone());
                library.snapshot.equalizer_profiles.clear();
                library.deleted_equalizer_profiles.push(profile_key.clone());
                Some(library)
            })
            .unwrap();
        let deleted = store.load_library().unwrap().unwrap();
        assert_eq!(deleted.deleted_quick_presets, vec![first_key.clone()]);
        assert_eq!(
            deleted.deleted_equalizer_profiles,
            vec![profile_key.clone()]
        );
        let after_delete = store.load_versioned_library().unwrap().unwrap();
        assert_eq!(after_delete.revision_clock, initial_clock);
        assert_eq!(
            after_delete.quick_preset_revision(&second_key),
            Some(second_initial),
            "deleting another record keeps the surviving version"
        );

        // Adding a new preset keeps both deletion markers and advances the clock.
        store
            .update_library(|current| {
                let mut library = current?.library.clone();
                library
                    .snapshot
                    .quick_presets
                    .push(quick_preset("A3954", "Новый", true));
                Some(library)
            })
            .unwrap();
        let added = store.load_library().unwrap().unwrap();
        assert_eq!(added.deleted_quick_presets, vec![first_key.clone()]);
        assert_eq!(added.deleted_equalizer_profiles, vec![profile_key.clone()]);
        let after_add = store.load_versioned_library().unwrap().unwrap();
        let added_revision = after_add
            .quick_preset_revision(&key("A3954", "Новый"))
            .unwrap();
        assert!(after_add.revision_clock > initial_clock);
        assert_eq!(after_add.revision_clock, added_revision);
        assert_eq!(
            after_add.quick_preset_revision(&second_key),
            Some(second_initial)
        );

        // Re-creating the deleted preset clears only its marker and never reuses its old version.
        store
            .update_library(|current| {
                let mut library = current?.library.clone();
                library
                    .snapshot
                    .quick_presets
                    .push(quick_preset("A3954", "Первый", false));
                Some(library)
            })
            .unwrap();
        let recreated_library = store.load_library().unwrap().unwrap();
        assert!(
            recreated_library.deleted_quick_presets.is_empty(),
            "a live record clears its own delete marker"
        );
        assert_eq!(
            recreated_library.deleted_equalizer_profiles,
            vec![profile_key]
        );
        let recreated = store.load_versioned_library().unwrap().unwrap();
        let recreated_revision = recreated.quick_preset_revision(&first_key).unwrap();
        assert!(recreated_revision > first_initial);
        assert!(recreated_revision > added_revision);
        assert!(recreated.revision_clock > after_add.revision_clock);
        assert!(recreated.revision_clock >= recreated_revision);

        // An update that returns None leaves the committed bytes untouched.
        let before = fs::read(&path).unwrap();
        store
            .update_library(|current| {
                assert_eq!(&current.unwrap().library, &recreated_library);
                None
            })
            .unwrap();
        assert_eq!(fs::read(&path).unwrap(), before);
    }

    #[test]
    fn the_last_signed_record_version_is_still_assignable() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("profiles.json");
        let store = ProfileStore::new(&path);
        let last = i64::MAX.unsigned_abs();
        let contents = serde_json::json!({
            "schema_version": 2,
            "snapshot": {"equalizerProfiles": [], "quickPresets": []},
            "revision_clock": last - 1,
        });
        fs::write(&path, serde_json::to_vec(&contents).unwrap()).unwrap();
        store
            .replace(&ProfileSnapshot {
                equalizer_profiles: Vec::new(),
                quick_presets: vec![quick_preset("A3954", "Last", true)],
            })
            .unwrap();
        let committed = store.load_versioned_library().unwrap().unwrap();
        assert_eq!(committed.revision_clock, last);
        assert_eq!(
            committed.quick_preset_revision(&key("A3954", "Last")),
            Some(last)
        );
    }

    #[test]
    fn an_exhausted_revision_counter_is_a_typed_refusal() {
        for limit in [i64::MAX.unsigned_abs(), u64::MAX] {
            assert_exhausted_counter(limit);
        }
    }

    fn assert_exhausted_counter(limit: u64) {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("profiles.json");
        let record_key = key("A3954", "Старый");
        let exhausted = serde_json::json!({
            "schema_version": 2,
            "snapshot": {
                "equalizerProfiles": [],
                "quickPresets": [{"key": record_key.clone(), "fields": []}],
            },
            "quick_preset_revisions": [{"key": record_key.clone(), "revision": limit}],
            "revision_clock": limit,
        });
        fs::write(&path, serde_json::to_vec(&exhausted).unwrap()).unwrap();
        let store = ProfileStore::new(&path);

        // An unchanged library needs no new revision and still commits.
        store
            .update_library(|current| {
                let current = current.expect("the store exists");
                assert_eq!(current.revision_clock, limit);
                assert_eq!(current.quick_preset_revision(&record_key), Some(limit));
                Some(current.library.clone())
            })
            .unwrap();
        let committed = fs::read(&path).unwrap();

        // Adding a record would need the next value and is refused without touching the store.
        let error = store
            .update_library(|current| {
                let mut library = current?.library.clone();
                library
                    .snapshot
                    .quick_presets
                    .push(quick_preset("A3954", "Новый", true));
                Some(library)
            })
            .expect_err("an exhausted counter refuses a new revision");
        assert!(matches!(error, ProfileStoreError::RevisionExhausted));
        assert_eq!(
            fs::read(&path).unwrap(),
            committed,
            "the refused update leaves the committed store untouched"
        );

        let error = store
            .replace(&ProfileSnapshot {
                equalizer_profiles: Vec::new(),
                quick_presets: vec![quick_preset("A3954", "Новый", true)],
            })
            .expect_err("replace also refuses to overflow the counter");
        assert!(matches!(error, ProfileStoreError::RevisionExhausted));
        assert_eq!(fs::read(&path).unwrap(), committed);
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
