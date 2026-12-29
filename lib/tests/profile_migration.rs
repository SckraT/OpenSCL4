#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::{
        fs, io,
        path::Path,
        sync::Barrier,
        thread,
        time::{Duration, Instant},
    };

    use openscl4_profiles::{
        EqualizerProfile, PresetValue, ProfileKey, ProfileLibrary, ProfileSnapshot, ProfileStore,
        ProfileStoreError, QuickPreset, QuickPresetField,
    };
    use openscq30_lib::storage::{
        ProfileMergeOutcome, ProfileMigrationError, ProfileMigrationOutcome, merge_legacy_profiles,
        migrate_legacy_profiles,
    };
    use rusqlite::{Connection, OpenFlags};

    const MODEL: &str = "SoundcoreA3954";
    const PROFILE: &str = "В дороге";
    const PRESET_FIELDS: &str = r#"[
    {"settingId":"ambientSoundMode","value":{"type":"string","value":"normal"},"isEnabled":true},
    {"settingId":"ambientSoundMode","value":{"type":"string","value":"transparency"},"isEnabled":false},
    {"settingId":"volumeAdjustments","value":{"type":"i16Vec","value":[-120,0,135]},"isEnabled":true}
]"#;

    #[test]
    fn imports_desktop_and_android_profiles_without_replacing_the_source() {
        for filename in ["database.sqlite", "openscq30_lib.sqlite"] {
            let directory = tempfile::tempdir().unwrap();
            let source = directory.path().join(filename);
            let backup = directory.path().join("legacy-profiles.sqlite");
            let destination = directory.path().join("profiles.json");
            drop(fixture(&source));
            let original = fs::read(&source).unwrap();

            assert_eq!(
                migrate_legacy_profiles(&source, &backup, &destination).unwrap(),
                ProfileMigrationOutcome::Imported
            );

            let snapshot = ProfileStore::new(&destination).load().unwrap().unwrap();
            // a store names a model by its public code, not by the 1.x storage name
            assert_eq!(
                snapshot
                    .equalizer_profile("A3954", PROFILE)
                    .unwrap()
                    .volume_adjustments,
                [-120, 0, 135]
            );
            assert_eq!(
                snapshot
                    .equalizer_profile("A3062", PROFILE)
                    .unwrap()
                    .volume_adjustments,
                [0, 25]
            );
            assert!(
                snapshot.equalizer_profile(MODEL, PROFILE).is_none(),
                "the legacy storage name is not the store's model key"
            );
            let fields = &snapshot.quick_preset("A3954", PROFILE).unwrap().fields;
            assert_eq!(fields[0].setting_id, fields[1].setting_id);
            assert_eq!(fields[0].value, PresetValue::String("normal".to_owned()));
            assert_eq!(
                fields[1].value,
                PresetValue::String("transparency".to_owned())
            );
            assert!(fields[0].is_enabled);
            assert!(!fields[1].is_enabled);
            assert_eq!(fields[2].value, PresetValue::I16Vec(vec![-120, 0, 135]));
            assert_eq!(fs::read(&source).unwrap(), original);

            let copy =
                Connection::open_with_flags(&backup, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
            let count: i64 = copy
                .query_row("SELECT count(*) FROM quick_preset", [], |row| row.get(0))
                .unwrap();
            assert_eq!(count, 1);
        }
    }

    #[test]
    fn retries_from_the_retained_backup_and_keeps_later_edits() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("database.sqlite");
        let backup = directory.path().join("legacy-profiles.sqlite");
        let target_directory = directory.path().join("destination");
        let destination = target_directory.join("profiles.json");
        let connection = fixture(&source);

        assert!(matches!(
            migrate_legacy_profiles(&source, &backup, &destination),
            Err(ProfileMigrationError::Store(ProfileStoreError::Io(error)))
                if error.kind() == io::ErrorKind::NotFound
        ));
        assert!(backup.exists());
        assert!(!destination.exists());
        let retained = fs::read(&backup).unwrap();

        connection
            .execute("DELETE FROM equalizer_profile", [])
            .unwrap();
        drop(connection);
        fs::create_dir(target_directory).unwrap();
        assert_eq!(
            migrate_legacy_profiles(&source, &backup, &destination).unwrap(),
            ProfileMigrationOutcome::Imported
        );
        let store = ProfileStore::new(&destination);
        let original = store.load().unwrap().unwrap();
        assert_eq!(original.equalizer_profiles.len(), 2);

        let edited = ProfileSnapshot {
            equalizer_profiles: Vec::new(),
            ..original
        };
        store.replace(&edited).unwrap();
        let unavailable_source = directory.path().join("unavailable.sqlite");
        assert_eq!(
            migrate_legacy_profiles(&unavailable_source, &backup, &destination).unwrap(),
            ProfileMigrationOutcome::AlreadyActive
        );
        assert_eq!(store.load().unwrap(), Some(edited));
        assert_eq!(fs::read(&backup).unwrap(), retained);
    }

    #[test]
    fn invalid_legacy_data_does_not_publish_a_backup_or_partial_store() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("openscq30_lib.sqlite");
        let backup = directory.path().join("legacy-profiles.sqlite");
        let destination = directory.path().join("profiles.json");
        let connection = fixture(&source);
        connection
            .execute("UPDATE quick_preset SET fields = jsonb('{}')", [])
            .unwrap();
        let original = fs::read(&source).unwrap();

        assert!(matches!(
            migrate_legacy_profiles(&source, &backup, &destination),
            Err(ProfileMigrationError::InvalidRecord(_))
        ));
        assert!(!backup.exists());
        assert!(!destination.exists());
        assert_eq!(fs::read(&source).unwrap(), original);

        connection
            .execute(
                "UPDATE quick_preset SET fields = jsonb(?1)",
                [PRESET_FIELDS],
            )
            .unwrap();
        assert_eq!(
            migrate_legacy_profiles(&source, &backup, &destination).unwrap(),
            ProfileMigrationOutcome::Imported
        );
    }

    #[test]
    fn backup_includes_committed_updates_from_the_source_wal() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("database.sqlite");
        let backup = directory.path().join("legacy-profiles.sqlite");
        let destination = directory.path().join("profiles.json");
        let connection = fixture(&source);
        connection
            .execute_batch("PRAGMA journal_mode = WAL; PRAGMA wal_autocheckpoint = 0;")
            .unwrap();
        connection
            .execute(
                "UPDATE equalizer_profile SET volume_adjustments = '[22]' WHERE device_model = ?1",
                [MODEL],
            )
            .unwrap();
        assert!(directory.path().join("database.sqlite-wal").exists());

        assert_eq!(
            migrate_legacy_profiles(&source, &backup, &destination).unwrap(),
            ProfileMigrationOutcome::Imported
        );
        let snapshot = ProfileStore::new(destination).load().unwrap().unwrap();
        assert_eq!(
            snapshot
                .equalizer_profile("A3954", PROFILE)
                .unwrap()
                .volume_adjustments,
            [22]
        );
        let retained =
            Connection::open_with_flags(backup, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let gains: String = retained
            .query_row(
                "SELECT volume_adjustments FROM equalizer_profile WHERE device_model = ?1",
                [MODEL],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(gains, "[22]");
    }

    #[test]
    fn concurrent_imports_publish_one_complete_snapshot() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("database.sqlite");
        let backup = directory.path().join("legacy-profiles.sqlite");
        let destination = directory.path().join("profiles.json");
        drop(fixture(&source));
        let barrier = Barrier::new(2);

        let migrate = || {
            barrier.wait();
            migrate_legacy_profiles(&source, &backup, &destination).unwrap()
        };
        let (first, second) = thread::scope(|scope| {
            let first = scope.spawn(migrate);
            let second = migrate();
            (first.join().unwrap(), second)
        });
        assert!(matches!(
            (first, second),
            (
                ProfileMigrationOutcome::Imported,
                ProfileMigrationOutcome::AlreadyActive
            ) | (
                ProfileMigrationOutcome::AlreadyActive,
                ProfileMigrationOutcome::Imported
            )
        ));
        let snapshot = ProfileStore::new(destination).load().unwrap().unwrap();
        assert_eq!(snapshot.equalizer_profiles.len(), 2);
        assert_eq!(snapshot.quick_presets.len(), 1);
    }

    #[test]
    fn maps_known_storage_model_names_to_their_public_code_and_keeps_other_keys() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("database.sqlite");
        let backup = directory.path().join("legacy-profiles.sqlite");
        let destination = directory.path().join("profiles.json");
        let connection = fixture(&source);
        connection
            .execute_batch(
                "INSERT INTO equalizer_profile (device_model, name, volume_adjustments) VALUES
                    ('FutureModel', 'Name', '[5]'),
                    ('SoundcoreUnknownModel', 'Name', '[6]'),
                    ('SoundcoreDevelopment', 'Name', '[7]');",
            )
            .unwrap();
        drop(connection);

        assert_eq!(
            migrate_legacy_profiles(&source, &backup, &destination).unwrap(),
            ProfileMigrationOutcome::Imported
        );
        let snapshot = ProfileStore::new(destination).load().unwrap().unwrap();
        assert!(snapshot.equalizer_profile("A3954", PROFILE).is_some());
        assert!(snapshot.equalizer_profile("A3062", PROFILE).is_some());
        assert_eq!(
            snapshot
                .equalizer_profile("FutureModel", "Name")
                .expect("a record without the storage prefix is kept verbatim")
                .volume_adjustments,
            [5]
        );
        assert_eq!(
            snapshot
                .equalizer_profile("SoundcoreUnknownModel", "Name")
                .expect("a Soundcore-prefixed name the registry does not resolve is kept verbatim")
                .volume_adjustments,
            [6]
        );
        assert_eq!(
            snapshot
                .equalizer_profile("SoundcoreDevelopment", "Name")
                .expect("a legacy-only model without a public code is kept verbatim")
                .volume_adjustments,
            [7]
        );
    }

    #[test]
    fn merge_keeps_the_records_a_2_0_store_already_has_and_adds_the_missing_ones() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("database.sqlite");
        let backup = directory.path().join("legacy-profiles.sqlite");
        let destination = directory.path().join("profiles.json");
        drop(fixture(&source));
        // an earlier 2.0 build already saved a profile under the same model and name with different values,
        // and one for another model: neither is a conflict the 1.x data may overwrite
        let store = ProfileStore::new(&destination);
        store
            .replace(&ProfileSnapshot {
                equalizer_profiles: vec![
                    EqualizerProfile {
                        key: ProfileKey {
                            model: "A3954".to_owned(),
                            name: PROFILE.to_owned(),
                        },
                        volume_adjustments: vec![9],
                    },
                    EqualizerProfile {
                        key: ProfileKey {
                            model: "A3004".to_owned(),
                            name: "Другое".to_owned(),
                        },
                        volume_adjustments: vec![1],
                    },
                ],
                quick_presets: Vec::new(),
            })
            .unwrap();

        assert_eq!(
            merge_legacy_profiles(&source, &backup, &destination).unwrap(),
            ProfileMergeOutcome { imported: 2 },
            "the fixture has one extra profile for another model and one quick preset"
        );

        let merged = store.load().unwrap().unwrap();
        assert_eq!(
            merged
                .equalizer_profile("A3954", PROFILE)
                .unwrap()
                .volume_adjustments,
            [9],
            "the 2.0 record wins the same model and name"
        );
        assert_eq!(
            merged
                .equalizer_profile("A3004", "Другое")
                .unwrap()
                .volume_adjustments,
            [1]
        );
        assert_eq!(
            merged
                .equalizer_profile("A3062", PROFILE)
                .unwrap()
                .volume_adjustments,
            [0, 25]
        );
        assert!(merged.quick_preset("A3954", PROFILE).is_some());
        assert_eq!(merged.equalizer_profiles.len(), 3);
        assert_eq!(merged.quick_presets.len(), 1);
    }

    #[test]
    fn a_repeated_merge_keeps_newer_records_and_does_not_resurrect_deleted_ones() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("database.sqlite");
        let backup = directory.path().join("legacy-profiles.sqlite");
        let destination = directory.path().join("profiles.json");
        drop(fixture(&source));
        assert_eq!(
            merge_legacy_profiles(&source, &backup, &destination).unwrap(),
            ProfileMergeOutcome { imported: 3 }
        );

        let store = ProfileStore::new(&destination);
        let mut library = store.load_library().unwrap().unwrap();
        // A 2.0 edit of the A3062 profile keeps its fresher value over the 1.x data.
        library
            .snapshot
            .equalizer_profiles
            .iter_mut()
            .find(|profile| profile.key.model == "A3062")
            .unwrap()
            .volume_adjustments = vec![42];
        // Delete the A3954 profile and the quick preset from the 2.0 store.
        let deleted_profile = ProfileKey {
            model: "A3954".into(),
            name: PROFILE.into(),
        };
        let deleted_preset = ProfileKey {
            model: "A3954".into(),
            name: PROFILE.into(),
        };
        library
            .snapshot
            .equalizer_profiles
            .retain(|profile| profile.key != deleted_profile);
        library
            .snapshot
            .quick_presets
            .retain(|preset| preset.key != deleted_preset);
        library.deleted_equalizer_profiles.push(deleted_profile);
        library.deleted_quick_presets.push(deleted_preset.clone());
        store.replace_library(&library).unwrap();
        let stored = std::fs::read(&destination).unwrap();

        assert_eq!(
            merge_legacy_profiles(&source, &backup, &destination).unwrap(),
            ProfileMergeOutcome { imported: 0 }
        );
        assert_eq!(
            std::fs::read(&destination).unwrap(),
            stored,
            "a merge that would only resurrect deleted or conflict with newer records leaves the store untouched"
        );
        let reopened = store.load_library().unwrap().unwrap();
        assert!(
            reopened
                .snapshot
                .equalizer_profile("A3954", PROFILE)
                .is_none(),
            "a deleted 2.0 profile is not resurrected from the retained 1.x snapshot"
        );
        assert!(
            reopened.snapshot.quick_preset("A3954", PROFILE).is_none(),
            "a deleted 2.0 preset is not resurrected from the retained 1.x snapshot"
        );
        assert_eq!(
            reopened
                .snapshot
                .equalizer_profile("A3062", PROFILE)
                .unwrap()
                .volume_adjustments,
            vec![42],
            "the fresher 2.0 value wins"
        );
        assert_eq!(reopened.deleted_equalizer_profiles.len(), 1);
        assert_eq!(reopened.deleted_quick_presets.len(), 1);
    }

    #[test]
    fn a_second_merge_adds_nothing_and_does_not_rewrite_the_store() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("database.sqlite");
        let backup = directory.path().join("legacy-profiles.sqlite");
        let destination = directory.path().join("profiles.json");
        drop(fixture(&source));

        assert_eq!(
            merge_legacy_profiles(&source, &backup, &destination).unwrap(),
            ProfileMergeOutcome { imported: 3 }
        );
        let active = fs::read(&destination).unwrap();
        assert_eq!(
            merge_legacy_profiles(&source, &backup, &destination).unwrap(),
            ProfileMergeOutcome { imported: 0 },
            "the retried merge finds every key already in the store"
        );
        assert_eq!(
            fs::read(&destination).unwrap(),
            active,
            "a merge that adds nothing leaves the active store untouched"
        );
    }

    #[test]
    fn merge_finishes_an_interrupted_import_without_the_source() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("database.sqlite");
        let backup = directory.path().join("legacy-profiles.sqlite");
        let destination = directory.path().join("profiles.json");
        drop(fixture(&source));

        // an earlier attempt retained the snapshot but could not publish the store
        let missing_parent = directory.path().join("not-a-directory");
        assert!(matches!(
            merge_legacy_profiles(&source, &backup, &missing_parent.join("profiles.json")),
            Err(ProfileMigrationError::Store(ProfileStoreError::Io(_)))
        ));
        assert!(backup.try_exists().unwrap());
        let retained = fs::read(&backup).unwrap();
        fs::remove_file(&source).unwrap();

        assert_eq!(
            merge_legacy_profiles(&source, &backup, &destination).unwrap(),
            ProfileMergeOutcome { imported: 3 },
            "the retained snapshot supplies the snapshot when the source is gone"
        );
        let merged = ProfileStore::new(&destination).load().unwrap().unwrap();
        assert_eq!(
            merged
                .equalizer_profile("A3954", PROFILE)
                .unwrap()
                .volume_adjustments,
            [-120, 0, 135]
        );
        assert_eq!(fs::read(&backup).unwrap(), retained);
    }

    #[test]
    fn merge_keeps_the_store_when_the_source_cannot_be_read() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("database.sqlite");
        let backup = directory.path().join("legacy-profiles.sqlite");
        let destination = directory.path().join("profiles.json");
        let store = ProfileStore::new(&destination);
        store
            .replace(&ProfileSnapshot {
                equalizer_profiles: vec![EqualizerProfile {
                    key: ProfileKey {
                        model: "A3954".to_owned(),
                        name: PROFILE.to_owned(),
                    },
                    volume_adjustments: vec![9],
                }],
                quick_presets: Vec::new(),
            })
            .unwrap();
        let active = fs::read(&destination).unwrap();
        fs::write(&source, b"not a sqlite database").unwrap();

        assert!(matches!(
            merge_legacy_profiles(&source, &backup, &destination),
            Err(ProfileMigrationError::Sqlite(_))
        ));
        assert_eq!(
            fs::read(&destination).unwrap(),
            active,
            "an unreadable source must not change the active store"
        );
        assert_eq!(store.load().unwrap().unwrap().equalizer_profiles.len(), 1);
    }

    #[test]
    fn merge_matches_raw_1_x_model_keys_for_live_and_deleted_records() {
        let raw_key = ProfileKey {
            model: MODEL.to_owned(),
            name: PROFILE.to_owned(),
        };

        // A raw-key live profile and preset written before the model-code normalization win the
        // conflict with the normalized legacy keys: they are neither duplicated nor overwritten.
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("database.sqlite");
        let backup = directory.path().join("legacy-profiles.sqlite");
        let destination = directory.path().join("profiles.json");
        drop(fixture(&source));
        let store = ProfileStore::new(&destination);
        store
            .replace(&ProfileSnapshot {
                equalizer_profiles: vec![EqualizerProfile {
                    key: raw_key.clone(),
                    volume_adjustments: vec![9],
                }],
                quick_presets: vec![QuickPreset {
                    key: raw_key.clone(),
                    fields: vec![QuickPresetField {
                        setting_id: "ambientSoundMode".into(),
                        value: PresetValue::String("raw".into()),
                        is_enabled: true,
                    }],
                }],
            })
            .unwrap();
        assert_eq!(
            merge_legacy_profiles(&source, &backup, &destination).unwrap(),
            ProfileMergeOutcome { imported: 1 },
            "only the missing A3062 profile is added; raw-key A3954 records are already present"
        );
        let merged = store.load().unwrap().unwrap();
        assert_eq!(merged.equalizer_profiles.len(), 2);
        assert_eq!(merged.quick_presets.len(), 1);
        assert_eq!(
            merged
                .equalizer_profiles
                .iter()
                .find(|profile| profile.key == raw_key)
                .unwrap()
                .volume_adjustments,
            vec![9]
        );
        assert!(
            merged
                .equalizer_profiles
                .iter()
                .all(|profile| !(profile.key.model == "A3954" && profile.key.name == PROFILE)),
            "the merge must not add a normalized duplicate next to the raw live key"
        );
        assert_eq!(
            merged.quick_presets[0].fields[0].value,
            PresetValue::String("raw".into())
        );

        // Deleted raw keys block the normalized legacy records as well.
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("database.sqlite");
        let backup = directory.path().join("legacy-profiles.sqlite");
        let destination = directory.path().join("profiles.json");
        drop(fixture(&source));
        let store = ProfileStore::new(&destination);
        store
            .replace_library(&ProfileLibrary {
                snapshot: ProfileSnapshot::default(),
                deleted_equalizer_profiles: vec![raw_key.clone()],
                deleted_quick_presets: vec![raw_key.clone()],
            })
            .unwrap();
        assert_eq!(
            merge_legacy_profiles(&source, &backup, &destination).unwrap(),
            ProfileMergeOutcome { imported: 1 },
            "only the unrelated A3062 profile is imported; deleted raw-key A3954 records stay deleted"
        );
        let reopened = store.load_library().unwrap().unwrap();
        assert!(
            reopened
                .snapshot
                .equalizer_profiles
                .iter()
                .all(|profile| profile.key.model != "A3954"),
            "a raw-key deletion marker blocks the normalized legacy profile"
        );
        assert!(
            reopened
                .snapshot
                .quick_presets
                .iter()
                .all(|preset| preset.key.model != "A3954"),
            "a raw-key deletion marker blocks the normalized legacy preset"
        );
        assert_eq!(reopened.deleted_equalizer_profiles, vec![raw_key.clone()]);
        assert_eq!(reopened.deleted_quick_presets, vec![raw_key]);
    }

    fn fixture(path: &Path) -> Connection {
        let connection = Connection::open(path).unwrap();
        connection
            .execute_batch(include_str!("../src/storage/migrations/0.sql"))
            .unwrap();
        connection.execute(
        "INSERT INTO equalizer_profile (device_model, name, volume_adjustments) VALUES (?1, ?2, ?3)",
        (MODEL, PROFILE, "[-120,0,135]"),
    ).unwrap();
        connection.execute(
        "INSERT INTO equalizer_profile (device_model, name, volume_adjustments) VALUES (?1, ?2, ?3)",
        ("SoundcoreA3062", PROFILE, "[0,25]"),
    ).unwrap();
        connection
            .execute(
                "INSERT INTO quick_preset (device_model, name, fields) VALUES (?1, ?2, jsonb(?3))",
                (MODEL, PROFILE, PRESET_FIELDS),
            )
            .unwrap();
        connection
    }

    /// Waits until the merge staged its copy of the source database.
    ///
    /// The staged file appears after the merge read the destination store and before it opens the
    /// source, so its appearance is an observable point that pins the interleaving: the merge read the
    /// destination before `mutate_destination` ran. The wait observes that event, so no assertion
    /// depends on how long it takes.
    fn await_staged_backup(backup: &Path) {
        let directory = backup.parent().expect("the backup has a directory");
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let staged = fs::read_dir(directory)
                .expect("the backup directory is readable")
                .filter_map(Result::ok)
                .any(|entry| entry.path() != backup);
            if staged {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "the merge staged its copy of the source before reading it"
            );
            thread::sleep(Duration::from_millis(1));
        }
    }

    /// Starts a merge while the source database is held under an EXCLUSIVE
    /// transaction, runs `mutate_destination`, then releases the source and
    /// joins the merge.
    ///
    /// The merge cannot leave its source backup until COMMIT, so its store
    /// transaction always runs after `mutate_destination` has committed. The
    /// mutation transaction can therefore deterministically assert that the
    /// merge has not committed yet, and the final state after `join` proves the
    /// merge transaction observed the change. Waiting for the staged copy pins
    /// the other half of the interleaving: a merge that published the library it
    /// read before `mutate_destination` ran would lose the change.
    fn merge_while_source_is_locked(
        source: &Path,
        backup: &Path,
        destination: &Path,
        mutate_destination: impl FnOnce(),
    ) -> ProfileMergeOutcome {
        let db = fixture(source);
        db.execute_batch("PRAGMA journal_mode=DELETE; BEGIN EXCLUSIVE")
            .unwrap();
        let worker_source = source.to_path_buf();
        let worker_backup = backup.to_path_buf();
        let worker_destination = destination.to_path_buf();
        let worker = thread::spawn(move || {
            merge_legacy_profiles(&worker_source, &worker_backup, &worker_destination)
        });
        await_staged_backup(backup);
        mutate_destination();
        db.execute_batch("COMMIT").unwrap();
        worker.join().unwrap().unwrap()
    }

    #[test]
    fn a_migration_cannot_resurrect_a_record_deleted_meanwhile() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("legacy.sqlite");
        let backup_dir = directory.path().join("backup");
        fs::create_dir(&backup_dir).unwrap();
        let backup = backup_dir.join("copy.sqlite");
        let destination = directory.path().join("profiles.json");
        let store = ProfileStore::new(&destination);
        let key = ProfileKey {
            model: "A3954".into(),
            name: "X".into(),
        };
        store
            .replace(&ProfileSnapshot {
                quick_presets: vec![QuickPreset {
                    key: key.clone(),
                    fields: vec![],
                }],
                ..Default::default()
            })
            .unwrap();

        let outcome = merge_while_source_is_locked(&source, &backup, &destination, || {
            store
                .update_library(|current| {
                    let current = current.expect("the seeded store exists");
                    assert!(
                        current
                            .library
                            .snapshot
                            .quick_preset("A3954", "X")
                            .is_some(),
                        "the merge transaction has not committed yet"
                    );
                    let mut library = current.library.clone();
                    library.snapshot.quick_presets.clear();
                    library.deleted_quick_presets.push(key.clone());
                    Some(library)
                })
                .unwrap();
            assert_eq!(
                store.load_library().unwrap().unwrap().deleted_quick_presets,
                vec![key.clone()]
            );
        });
        assert!(outcome.imported > 0);
        let after = store.load_library().unwrap().unwrap();
        assert!(
            after.snapshot.quick_preset("A3954", "X").is_none(),
            "X resurrected, deletion marker retained: {}",
            after.deleted_quick_presets.contains(&key)
        );
        assert_eq!(after.deleted_quick_presets, vec![key]);
    }

    #[test]
    fn a_migration_does_not_overwrite_a_profile_edited_meanwhile() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("legacy.sqlite");
        let backup_dir = directory.path().join("backup");
        fs::create_dir(&backup_dir).unwrap();
        let backup = backup_dir.join("copy.sqlite");
        let destination = directory.path().join("profiles.json");
        let store = ProfileStore::new(&destination);
        store
            .replace(&ProfileSnapshot {
                equalizer_profiles: vec![EqualizerProfile {
                    key: ProfileKey {
                        model: "A3954".into(),
                        name: PROFILE.into(),
                    },
                    volume_adjustments: vec![9],
                }],
                quick_presets: Vec::new(),
            })
            .unwrap();

        let outcome = merge_while_source_is_locked(&source, &backup, &destination, || {
            store
                .update_library(|current| {
                    let current = current.expect("the seeded store exists");
                    assert_eq!(
                        current
                            .library
                            .snapshot
                            .equalizer_profile("A3954", PROFILE)
                            .expect("the seeded profile exists")
                            .volume_adjustments,
                        vec![9],
                        "the merge transaction has not committed yet"
                    );
                    let mut library = current.library.clone();
                    library
                        .snapshot
                        .equalizer_profiles
                        .iter_mut()
                        .find(|profile| profile.key.model == "A3954" && profile.key.name == PROFILE)
                        .expect("the profile exists")
                        .volume_adjustments = vec![42];
                    Some(library)
                })
                .unwrap();
        });
        assert_eq!(outcome, ProfileMergeOutcome { imported: 2 });
        let merged = store.load().unwrap().unwrap();
        assert_eq!(
            merged
                .equalizer_profile("A3954", PROFILE)
                .unwrap()
                .volume_adjustments,
            vec![42],
            "the edit committed during the merge wins over the stale legacy value"
        );
        assert_eq!(
            merged
                .equalizer_profile("A3062", PROFILE)
                .unwrap()
                .volume_adjustments,
            vec![0, 25]
        );
        assert!(merged.quick_preset("A3954", PROFILE).is_some());
    }

    #[test]
    fn a_migration_does_not_lose_a_preset_created_meanwhile() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("legacy.sqlite");
        let backup_dir = directory.path().join("backup");
        fs::create_dir(&backup_dir).unwrap();
        let backup = backup_dir.join("copy.sqlite");
        let destination = directory.path().join("profiles.json");
        let store = ProfileStore::new(&destination);
        store
            .replace(&ProfileSnapshot {
                equalizer_profiles: Vec::new(),
                quick_presets: vec![QuickPreset {
                    key: ProfileKey {
                        model: "A3954".into(),
                        name: "Существующий".into(),
                    },
                    fields: Vec::new(),
                }],
            })
            .unwrap();
        let new_key = ProfileKey {
            model: "A3954".into(),
            name: "Новый".into(),
        };

        let mut created_revision = 0;
        let outcome = merge_while_source_is_locked(&source, &backup, &destination, || {
            store
                .update_library(|current| {
                    let current = current.expect("the seeded store exists");
                    assert!(
                        current
                            .library
                            .snapshot
                            .quick_preset("A3954", PROFILE)
                            .is_none(),
                        "the legacy preset is not imported before the merge transaction commits"
                    );
                    assert!(
                        current
                            .library
                            .snapshot
                            .quick_preset("A3954", "Существующий")
                            .is_some(),
                        "the seeded preset exists before the merge transaction"
                    );
                    let mut library = current.library.clone();
                    library.snapshot.quick_presets.push(QuickPreset {
                        key: new_key.clone(),
                        fields: Vec::new(),
                    });
                    Some(library)
                })
                .unwrap();
            created_revision = store
                .load_versioned_library()
                .unwrap()
                .unwrap()
                .quick_preset_revision(&new_key)
                .expect("the created preset has a revision");
        });
        assert_eq!(outcome, ProfileMergeOutcome { imported: 3 });
        let versioned = store.load_versioned_library().unwrap().unwrap();
        assert!(
            versioned
                .library
                .snapshot
                .quick_preset("A3954", "Существующий")
                .is_some()
        );
        assert!(
            versioned
                .library
                .snapshot
                .quick_preset("A3954", "Новый")
                .is_some()
        );
        assert!(
            versioned
                .library
                .snapshot
                .quick_preset("A3954", PROFILE)
                .is_some()
        );
        assert_eq!(
            versioned.quick_preset_revision(&new_key),
            Some(created_revision),
            "the merge keeps the revision of the preset created meanwhile"
        );
        assert!(created_revision > 0);
    }

    #[test]
    fn a_migration_cannot_resurrect_a_legacy_record_deleted_meanwhile() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("legacy.sqlite");
        let backup_dir = directory.path().join("backup");
        fs::create_dir(&backup_dir).unwrap();
        let backup = backup_dir.join("copy.sqlite");
        let destination = directory.path().join("profiles.json");
        let store = ProfileStore::new(&destination);
        let deleted_key = ProfileKey {
            model: "A3954".into(),
            name: PROFILE.into(),
        };
        store
            .replace(&ProfileSnapshot {
                equalizer_profiles: vec![EqualizerProfile {
                    key: deleted_key.clone(),
                    volume_adjustments: vec![9],
                }],
                quick_presets: Vec::new(),
            })
            .unwrap();

        let outcome = merge_while_source_is_locked(&source, &backup, &destination, || {
            store
                .update_library(|current| {
                    let current = current.expect("the seeded store exists");
                    assert_eq!(
                        current
                            .library
                            .snapshot
                            .equalizer_profile("A3954", PROFILE)
                            .expect("the seeded profile exists")
                            .volume_adjustments,
                        vec![9],
                        "the merge transaction has not committed yet"
                    );
                    assert!(
                        current
                            .library
                            .snapshot
                            .equalizer_profile("A3062", PROFILE)
                            .is_none(),
                        "the legacy profile is not imported before the merge transaction commits"
                    );
                    let mut library = current.library.clone();
                    library
                        .snapshot
                        .equalizer_profiles
                        .retain(|profile| profile.key != deleted_key);
                    library.deleted_equalizer_profiles.push(deleted_key.clone());
                    Some(library)
                })
                .unwrap();
        });
        assert_eq!(outcome, ProfileMergeOutcome { imported: 2 });
        let after = store.load_library().unwrap().unwrap();
        assert!(
            after.snapshot.equalizer_profile("A3954", PROFILE).is_none(),
            "a legacy profile deleted during the merge is not resurrected"
        );
        assert_eq!(after.deleted_equalizer_profiles, vec![deleted_key]);
        assert!(after.snapshot.equalizer_profile("A3062", PROFILE).is_some());
        assert!(after.snapshot.quick_preset("A3954", PROFILE).is_some());
    }
}
