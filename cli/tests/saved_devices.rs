//! Acceptance tests for saved-device storage through the headless CLI.
//!
//! Every case runs the real `openscl4-cli` binary in an isolated configuration and database
//! directory. The 1.x fixture writes the released schema directly instead of calling the storage
//! migration or the session under test, so it is an independent reference for the recorded data.
//! Addresses are synthetic locally administered values.

#[cfg(test)]
mod tests {
    use std::{
        fs,
        path::{Path, PathBuf},
        process::{Command, Output},
    };

    use rusqlite::{Connection, params};
    use serde_json::Value;
    use tempfile::tempdir;

    const DEMO_MAC: &str = "02:00:00:00:00:01";
    const NEIGHBOR_MAC: &str = "02:00:00:00:00:02";
    const UNKNOWN_MAC: &str = "02:00:00:00:00:99";
    const A3954: &str = "SoundcoreA3954";
    const A3953: &str = "SoundcoreA3953";

    /// The released OpenSCL4 1.x saved-device schema (`user_version = 1`).
    ///
    /// The repository keeps no independent dump of a released 1.x database. This fixture writes the
    /// released tables and version directly, so the test oracle does not come from the code under
    /// test.
    const LEGACY_1X_SCHEMA: &str = r#"
CREATE TABLE paired_device (
    mac_address TEXT NOT NULL UNIQUE,
    model TEXT NOT NULL,
    is_demo INTEGER NOT NULL,
    created_at INTEGER NOT NULL DEFAULT (strftime('%s'))
) STRICT;
CREATE INDEX idx_paired_device_created_at ON paired_device (model);

CREATE TABLE quick_preset (
    device_model TEXT NOT NULL,
    name TEXT NOT NULL,
    fields BLOB NOT NULL CHECK(json_valid(fields, 4)),
    created_at INTEGER NOT NULL DEFAULT (strftime('%s'))
) STRICT;
CREATE UNIQUE INDEX idx_quick_preset_device_model_name ON quick_preset (device_model, name);

CREATE TABLE equalizer_profile (
    device_model TEXT NOT NULL,
    name TEXT NOT NULL,
    volume_adjustments TEXT NOT NULL CHECK(json_valid(volume_adjustments)),
    created_at INTEGER NOT NULL DEFAULT (strftime('%s'))
) STRICT;
CREATE UNIQUE INDEX idx_equalizer_profile_name ON equalizer_profile (device_model, name);
CREATE UNIQUE INDEX idx_equalizer_profile_volume_adjustments ON equalizer_profile (device_model, volume_adjustments);
"#;

    struct Isolated {
        _dir: tempfile::TempDir,
        config: PathBuf,
        database: PathBuf,
    }

    impl Isolated {
        fn new() -> Self {
            let dir = tempdir().expect("temporary directory");
            let config = dir.path().join("config");
            fs::create_dir_all(&config).expect("config directory");
            let database = dir.path().join("data").join("database.sqlite");
            Self {
                _dir: dir,
                config,
                database,
            }
        }

        fn run(&self, args: &[&str]) -> Output {
            let mut command = Command::new(env!("CARGO_BIN_EXE_openscl4-cli"));
            command.env("XDG_CONFIG_HOME", &self.config);
            command.env("APPDATA", &self.config);
            command.env("LOCALAPPDATA", &self.config);
            command.env("OPENSCL4_DATABASE_PATH", &self.database);
            command.args(args).output().expect("run openscl4-cli")
        }

        /// Writes an empty existing file at the database path; the session path used to migrate it.
        fn write_unmigrated_database(&self) {
            fs::create_dir_all(self.database.parent().expect("database parent"))
                .expect("database directory");
            fs::write(&self.database, []).expect("write unmigrated database");
        }

        fn write_legacy_1x(&self, records: &[(&str, &str, bool)]) {
            fs::create_dir_all(self.database.parent().expect("database parent"))
                .expect("database directory");
            let connection = Connection::open(&self.database).expect("open legacy database");
            connection
                .execute_batch(LEGACY_1X_SCHEMA)
                .expect("create the 1.x schema");
            connection
                .execute_batch("PRAGMA user_version = 1;")
                .expect("mark the 1.x schema version");
            for &(mac, model, is_demo) in records {
                connection
                .execute(
                    "INSERT INTO paired_device (mac_address, model, is_demo) VALUES (?1, ?2, ?3)",
                    params![mac, model, is_demo],
                )
                .expect("insert a 1.x saved device");
            }
        }

        fn user_version(&self) -> i64 {
            Connection::open(&self.database)
                .expect("open the database")
                .query_row("SELECT user_version FROM pragma_user_version", [], |row| {
                    row.get(0)
                })
                .expect("read the schema version")
        }
    }

    fn stdout(output: &Output) -> String {
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    fn stderr(output: &Output) -> String {
        String::from_utf8_lossy(&output.stderr).into_owned()
    }

    fn paired_list(isolated: &Isolated) -> Value {
        let output = isolated.run(&["paired-devices", "list", "--json"]);
        assert!(
            output.status.success(),
            "paired-devices list --json failed: {}",
            stderr(&output)
        );
        serde_json::from_slice(&output.stdout).expect("paired-devices list --json is JSON")
    }

    /// Asserts that an error or log line names no form of the synthetic address.
    fn assert_no_identifier(text: &str, mac: &str) {
        let lower = text.to_lowercase();
        let forms = [
            mac.to_lowercase(),
            mac.replace(':', "").to_lowercase(),
            mac.replace(':', "-").to_lowercase(),
            mac.replace(':', " ").to_lowercase(),
        ];
        for form in forms {
            assert!(
                !lower.contains(&form),
                "the raw address leaked as {form}: {text}"
            );
        }
    }

    fn rust_sources(directory: &Path, manifest: &Path) -> Vec<(PathBuf, String)> {
        let mut sources = Vec::new();
        let mut pending = vec![directory.to_path_buf()];
        while let Some(current) = pending.pop() {
            let entries = fs::read_dir(&current).expect("read source directory");
            for entry in entries {
                let path = entry.expect("source entry").path();
                if path.is_dir() {
                    pending.push(path);
                } else if path.extension().is_some_and(|extension| extension == "rs") {
                    let relative = path
                        .strip_prefix(manifest)
                        .expect("source inside the manifest")
                        .to_path_buf();
                    let source = fs::read_to_string(&path).expect("read a CLI source file");
                    sources.push((relative, source));
                }
            }
        }
        sources.sort();
        sources
    }

    #[test]
    fn missing_database_is_not_created_until_a_device_is_added() {
        let isolated = Isolated::new();
        assert!(!isolated.database.exists());

        let output = isolated.run(&["paired-devices", "list"]);
        assert!(
            output.status.success(),
            "listing a missing database failed: {}",
            stderr(&output)
        );
        assert_eq!(stdout(&output), "Device Model\tMAC Address\tDemo Mode\n");
        assert!(
            !isolated.database.exists(),
            "paired-devices list must not create the database"
        );
        assert!(
            !isolated
                .database
                .parent()
                .expect("database parent")
                .exists(),
            "paired-devices list must not create the database directory"
        );

        let output = isolated.run(&["paired-devices", "list", "--json"]);
        assert!(output.status.success());
        assert_eq!(stdout(&output), "[]\n");
        assert!(!isolated.database.exists());

        let output = isolated.run(&["paired-devices", "remove", "--mac-address", DEMO_MAC]);
        assert!(
            output.status.success(),
            "removing from a missing database keeps the idempotent result: {}",
            stderr(&output)
        );
        assert_eq!(stdout(&output), "Unpaired\n");
        assert!(!isolated.database.exists());

        let output = isolated.run(&["device", "--mac-address", DEMO_MAC, "list-settings"]);
        assert_eq!(output.status.code(), Some(1));
        let error = stderr(&output);
        assert!(
            error.contains("the selected device is not saved"),
            "an unsaved address is refused before opening a session: {error}"
        );
        assert_no_identifier(&error, DEMO_MAC);
        assert!(
            !isolated.database.exists(),
            "device lookup must not create the database"
        );
        assert!(
            !isolated
                .database
                .parent()
                .expect("database parent")
                .exists()
        );

        let output = isolated.run(&[
            "paired-devices",
            "add",
            "--mac-address",
            DEMO_MAC,
            "--model",
            A3954,
            "--demo",
        ]);
        assert!(
            output.status.success(),
            "pairing failed: {}",
            stderr(&output)
        );
        assert_eq!(stdout(&output), "Paired\n");
        assert!(
            isolated.database.exists(),
            "the first write creates the database"
        );
        assert_eq!(isolated.user_version(), 1);

        let listed = paired_list(&isolated);
        let records = listed.as_array().expect("saved devices array");
        assert_eq!(records.len(), 1);
        assert_eq!(records[0]["macAddress"], DEMO_MAC);
        assert_eq!(records[0]["model"], A3954);
        assert_eq!(records[0]["isDemo"], true);
    }

    #[test]
    fn existing_unmigrated_database_is_migrated_by_each_database_command() {
        // list
        let isolated = Isolated::new();
        isolated.write_unmigrated_database();
        let output = isolated.run(&["paired-devices", "list", "--json"]);
        assert!(
            output.status.success(),
            "listing an existing older database failed: {}",
            stderr(&output)
        );
        assert_eq!(stdout(&output), "[]\n");
        assert_eq!(
            isolated.user_version(),
            1,
            "an existing older database is migrated forward, matching the former CLI"
        );

        // add
        let isolated = Isolated::new();
        isolated.write_unmigrated_database();
        let output = isolated.run(&[
            "paired-devices",
            "add",
            "--mac-address",
            DEMO_MAC,
            "--model",
            A3954,
            "--demo",
        ]);
        assert!(output.status.success(), "{}", stderr(&output));
        assert_eq!(stdout(&output), "Paired\n");
        assert_eq!(isolated.user_version(), 1);
        let records = paired_list(&isolated);
        assert_eq!(records.as_array().expect("array").len(), 1);

        // remove
        let isolated = Isolated::new();
        isolated.write_unmigrated_database();
        let output = isolated.run(&["paired-devices", "remove", "--mac-address", DEMO_MAC]);
        assert!(output.status.success(), "{}", stderr(&output));
        assert_eq!(stdout(&output), "Unpaired\n");
        assert_eq!(isolated.user_version(), 1);

        // device
        let isolated = Isolated::new();
        isolated.write_unmigrated_database();
        let output = isolated.run(&["device", "--mac-address", DEMO_MAC, "list-settings"]);
        assert_eq!(output.status.code(), Some(1));
        assert!(
            stderr(&output).contains("the selected device is not saved"),
            "{}",
            stderr(&output)
        );
        assert_eq!(isolated.user_version(), 1);
    }

    #[test]
    fn future_schema_database_is_refused_without_writing() {
        let isolated = Isolated::new();
        isolated.write_legacy_1x(&[(DEMO_MAC, A3954, true)]);
        Connection::open(&isolated.database)
            .expect("open the database")
            .execute_batch("PRAGMA user_version = 2;")
            .expect("mark a newer schema version");
        let before = fs::read(&isolated.database).expect("read the database");

        let cases: &[&[&str]] = &[
            &["paired-devices", "list"],
            &["paired-devices", "list", "--json"],
            &[
                "paired-devices",
                "add",
                "--mac-address",
                NEIGHBOR_MAC,
                "--model",
                A3953,
                "--demo",
            ],
            &["paired-devices", "remove", "--mac-address", DEMO_MAC],
            &["device", "--mac-address", DEMO_MAC, "list-settings"],
        ];
        for args in cases {
            let output = isolated.run(args);
            assert_eq!(
                output.status.code(),
                Some(1),
                "{args:?} must refuse a newer schema: {}",
                stderr(&output)
            );
            let error = stderr(&output);
            assert!(
                error.contains("saved device database schema is not the current version"),
                "{args:?}: {error}"
            );
            assert_no_identifier(&error, DEMO_MAC);
            assert_no_identifier(&error, NEIGHBOR_MAC);
            let after = fs::read(&isolated.database).expect("read the database");
            assert_eq!(
                after, before,
                "{args:?} must not write the refused database"
            );
        }
    }

    #[test]
    fn legacy_1x_demo_a3954_lists_gets_sets_restores_and_reports_expected_errors() {
        let isolated = Isolated::new();
        isolated.write_legacy_1x(&[(DEMO_MAC, A3954, true), (NEIGHBOR_MAC, A3953, true)]);
        let before = fs::read(&isolated.database).expect("read the database");

        let listed = paired_list(&isolated);
        let records = listed.as_array().expect("saved devices array");
        assert_eq!(records.len(), 2);
        assert!(records.iter().any(|record| {
            record["macAddress"] == DEMO_MAC && record["model"] == A3954 && record["isDemo"] == true
        }));
        assert!(records.iter().any(|record| {
            record["macAddress"] == NEIGHBOR_MAC
                && record["model"] == A3953
                && record["isDemo"] == true
        }));
        assert_eq!(
            fs::read(&isolated.database).expect("read the database"),
            before,
            "listing a current 1.x database leaves the file unchanged"
        );

        let output = isolated.run(&[
            "device",
            "--mac-address",
            DEMO_MAC,
            "list-settings",
            "--json",
            "--no-categories",
        ]);
        assert!(
            output.status.success(),
            "list-settings failed: {}",
            stderr(&output)
        );
        let settings: Value = serde_json::from_slice(&output.stdout).expect("list-settings JSON");
        let ids = settings.as_object().expect("setting object");
        for expected in [
            "ambientSoundMode",
            "wearingDetection",
            "spatialAudio",
            "caseLanguage",
        ] {
            assert!(ids.contains_key(expected), "A3954 should list {expected}");
        }
        for reserved in ["serialNumber", "caseSerialNumber"] {
            assert!(!ids.contains_key(reserved), "{reserved} must not be listed");
        }
        assert!(!stdout(&output).contains(DEMO_MAC), "the address leaked");

        let output = isolated.run(&[
            "device",
            "--mac-address",
            DEMO_MAC,
            "setting",
            "--json",
            "--get",
            "ambientSoundMode",
        ]);
        assert!(output.status.success(), "{}", stderr(&output));
        let values: Value = serde_json::from_slice(&output.stdout).expect("--get JSON");
        assert_eq!(values[0]["settingId"], "ambientSoundMode");
        assert_eq!(
            values[0]["value"],
            serde_json::json!({"type": "string", "value": "NoiseCanceling"}),
            "the demo A3954 reference mode is reported"
        );

        // A reversible write confirmed by fresh reads: set Normal, confirm, restore the reference mode, confirm.
        let output = isolated.run(&[
            "device",
            "--mac-address",
            DEMO_MAC,
            "setting",
            "--json",
            "--set",
            "ambientSoundMode=Normal",
            "--get",
            "ambientSoundMode",
            "--set",
            "ambientSoundMode=NoiseCanceling",
            "--get",
            "ambientSoundMode",
        ]);
        assert!(
            output.status.success(),
            "the reversible cycle failed: {}",
            stderr(&output)
        );
        let values: Value = serde_json::from_slice(&output.stdout).expect("cycle JSON");
        let values = values.as_array().expect("reported values array");
        assert_eq!(values.len(), 2);
        assert_eq!(values[0]["settingId"], "ambientSoundMode");
        assert_eq!(
            values[0]["value"],
            serde_json::json!({"type": "string", "value": "Normal"})
        );
        assert_eq!(values[1]["settingId"], "ambientSoundMode");
        assert_eq!(
            values[1]["value"],
            serde_json::json!({"type": "string", "value": "NoiseCanceling"})
        );
        let reports = stderr(&output);
        assert!(
            reports.contains("ambientSoundMode: applied (String(\"Normal\"))"),
            "{reports}"
        );
        assert!(
            reports.contains("ambientSoundMode: applied (String(\"NoiseCanceling\"))"),
            "{reports}"
        );

        // A new invocation reads the reference value again.
        let output = isolated.run(&[
            "device",
            "--mac-address",
            DEMO_MAC,
            "setting",
            "--json",
            "--get",
            "ambientSoundMode",
        ]);
        assert!(output.status.success(), "{}", stderr(&output));
        let values: Value = serde_json::from_slice(&output.stdout).expect("restored JSON");
        assert_eq!(
            values[0]["value"],
            serde_json::json!({"type": "string", "value": "NoiseCanceling"})
        );

        // An unknown target is a typed selection error and names no address.
        let output = isolated.run(&["device", "--mac-address", UNKNOWN_MAC, "list-settings"]);
        assert_eq!(output.status.code(), Some(1));
        let error = stderr(&output);
        assert!(
            error.contains("Error: the selected device is not saved"),
            "{error}"
        );
        assert_no_identifier(&error, UNKNOWN_MAC);
        assert_no_identifier(&stdout(&output), UNKNOWN_MAC);

        // An unavailable operation is refused without sending a write.
        let output = isolated.run(&[
            "device",
            "--mac-address",
            DEMO_MAC,
            "setting",
            "--set",
            "serialNumber=0123456789ABCDEF",
        ]);
        assert_eq!(output.status.code(), Some(1));
        let out = stdout(&output);
        assert!(out.contains("unsupported setting for A3954"), "{out}");
        assert!(!out.contains("applied"), "{out}");
        let error = stderr(&output);
        assert!(!error.contains("unconfirmed"), "{error}");
        assert_no_identifier(&error, DEMO_MAC);

        let output = isolated.run(&[
            "device",
            "--mac-address",
            DEMO_MAC,
            "setting",
            "--get",
            "serialNumber",
        ]);
        assert_eq!(output.status.code(), Some(1));
        let error = stderr(&output);
        assert!(
            error.contains("does not use setting id serialNumber"),
            "{error}"
        );
        assert_no_identifier(&error, DEMO_MAC);
        assert_eq!(isolated.user_version(), 1);
    }

    #[test]
    fn changed_or_removed_record_never_controls_another_target() {
        let isolated = Isolated::new();
        isolated.write_legacy_1x(&[(DEMO_MAC, A3954, true), (NEIGHBOR_MAC, A3953, true)]);

        // Change the model saved behind DEMO_MAC; pairing replaces the record of that address.
        let output = isolated.run(&[
            "paired-devices",
            "add",
            "--mac-address",
            DEMO_MAC,
            "--model",
            A3953,
            "--demo",
        ]);
        assert!(output.status.success(), "{}", stderr(&output));
        assert_eq!(stdout(&output), "Paired\n");
        let listed = paired_list(&isolated);
        let records = listed.as_array().expect("saved devices array");
        assert_eq!(records.len(), 2, "the address is replaced, not duplicated");
        assert_eq!(
            records
                .iter()
                .filter(|record| record["macAddress"] == DEMO_MAC)
                .count(),
            1
        );
        assert!(
            records
                .iter()
                .any(|record| { record["macAddress"] == DEMO_MAC && record["model"] == A3953 })
        );
        assert!(
            records
                .iter()
                .any(|record| { record["macAddress"] == NEIGHBOR_MAC && record["model"] == A3953 })
        );

        let output = isolated.run(&[
            "device",
            "--mac-address",
            DEMO_MAC,
            "list-settings",
            "--json",
            "--no-categories",
        ]);
        assert!(output.status.success(), "{}", stderr(&output));
        let settings: Value = serde_json::from_slice(&output.stdout).expect("list-settings JSON");
        let ids = settings.as_object().expect("setting object");
        for expected in ["pressSensitivity", "windNoiseSuppression", "wearingTone"] {
            assert!(
                ids.contains_key(expected),
                "the replaced record must select A3953 settings: missing {expected}"
            );
        }
        for stale in ["caseLanguage", "easyChat"] {
            assert!(
                !ids.contains_key(stale),
                "the former A3954 target must not be controlled: {stale}"
            );
        }

        // Remove the record and try to write through its address.
        let output = isolated.run(&["paired-devices", "remove", "--mac-address", DEMO_MAC]);
        assert!(output.status.success(), "{}", stderr(&output));
        assert_eq!(stdout(&output), "Unpaired\n");
        let listed = paired_list(&isolated);
        let records = listed.as_array().expect("saved devices array");
        assert_eq!(records.len(), 1);
        assert_eq!(records[0]["macAddress"], NEIGHBOR_MAC);
        assert_eq!(records[0]["model"], A3953);

        let output = isolated.run(&[
            "device",
            "--mac-address",
            DEMO_MAC,
            "setting",
            "--set",
            "wearingTone=true",
        ]);
        assert_eq!(output.status.code(), Some(1));
        let error = stderr(&output);
        assert!(
            error.contains("the selected device is not saved"),
            "a removed record must not fall back to another target: {error}"
        );
        assert_no_identifier(&error, DEMO_MAC);
        assert!(
            !stdout(&output).contains("applied"),
            "no write may reach another target: {}",
            stdout(&output)
        );

        // The untouched neighbor stays reachable by its own address only.
        let output = isolated.run(&[
            "device",
            "--mac-address",
            NEIGHBOR_MAC,
            "list-settings",
            "--json",
            "--no-categories",
        ]);
        assert!(output.status.success(), "{}", stderr(&output));
    }

    #[test]
    fn product_cli_sources_do_not_call_the_legacy_session() {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        let sources = rust_sources(&manifest.join("src"), manifest);
        assert!(!sources.is_empty(), "no CLI sources were inspected");
        for (path, source) in &sources {
            for forbidden in ["OpenSCQ30Session", "openscq30_session"] {
                assert!(
                    !source.contains(forbidden),
                    "{} calls the legacy session through {forbidden}",
                    path.display()
                );
            }
        }

        let pair = sources
            .iter()
            .find(|(path, _)| path.ends_with(Path::new("cli").join("pair.rs")))
            .expect("cli/pair.rs is a CLI source");
        assert!(
            pair.1.contains("SavedDevicesStore"),
            "paired-devices reads the saved-devices store"
        );
        for forbidden in [
            "openscl4_transport",
            "openscl4_session",
            "SessionHandle",
            "virtual_device",
            "session::",
        ] {
            assert!(
                !pair.1.contains(forbidden),
                "paired-devices must not open a session or transport: {} references {forbidden}",
                pair.0.display()
            );
        }
    }

    #[test]
    fn headless_cli_manifest_has_no_graphics_dependency() {
        let manifest = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"))
            .expect("read the CLI manifest");
        assert!(
            manifest.contains("name = \"openscl4-cli\""),
            "the headless binary name is preserved"
        );
        for line in manifest.lines() {
            let trimmed = line.trim_start();
            if trimmed.starts_with('#') {
                continue;
            }
            let lower = trimmed.to_lowercase();
            for forbidden in ["slint", "openscq30-desktop", "libcosmic"] {
                assert!(
                    !lower.contains(forbidden),
                    "the headless CLI manifest must stay free of graphics dependencies: {trimmed}"
                );
            }
        }
    }

    fn isolated_command(config: &Path) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_openscl4-cli"));
        command
            .env("XDG_CONFIG_HOME", config)
            .env("APPDATA", config)
            .env("LOCALAPPDATA", config);
        command
            .env_remove("OPENSCL4_DATABASE_PATH")
            .env_remove("OPENSCQ30_DATABASE_PATH");
        // Linux honors XDG_CONFIG_HOME. Windows known folders ignore APPDATA,
        // so never start a database command there without an explicit sandbox.
        // The resolver unit test covers the default path on every platform.
        #[cfg(not(target_os = "linux"))]
        command.env(
            "OPENSCL4_DATABASE_PATH",
            config.join("openscl4/cli/database.sqlite"),
        );
        command
    }

    fn create_1x_db(path: &Path, mac: &str) -> Connection {
        fs::create_dir_all(path.parent().expect("database parent"))
            .expect("create database directory");
        let connection = Connection::open(path).expect("open fixture");
        connection
            .execute_batch(LEGACY_1X_SCHEMA)
            .expect("create 1.x schema");
        connection
            .execute_batch("PRAGMA user_version=1")
            .expect("schema version");
        connection
            .execute(
                "INSERT INTO paired_device(mac_address,model,is_demo) VALUES (?1,?2,1)",
                params![mac, A3954],
            )
            .expect("insert device");
        connection
    }

    fn add_at(config: &Path, new: Option<&Path>, old: Option<&Path>) -> Output {
        let mut command = isolated_command(config);
        if let Some(path) = new {
            command.env("OPENSCL4_DATABASE_PATH", path);
        }
        if let Some(path) = old {
            command.env("OPENSCQ30_DATABASE_PATH", path);
        }
        command
            .args([
                "paired-devices",
                "add",
                "--mac-address",
                NEIGHBOR_MAC,
                "--model",
                A3953,
                "--demo",
            ])
            .output()
            .expect("add device")
    }

    #[test]
    fn cli_database_selection_never_uses_the_desktop_or_original_client() {
        let isolated = Isolated::new();
        let prior = isolated.config.join("openscq30/database.sqlite");
        let desktop = isolated.config.join("openscl4/database.sqlite");
        drop(create_1x_db(&prior, DEMO_MAC));
        drop(create_1x_db(&desktop, UNKNOWN_MAC));
        let prior_before = fs::read(&prior).expect("source bytes");
        let desktop_before = fs::read(&desktop).expect("desktop bytes");
        let cli_path = isolated.config.join("openscl4/cli/database.sqlite");
        let list = isolated_command(&isolated.config)
            .args(["paired-devices", "list", "--json"])
            .output()
            .expect("list in the isolated CLI directory");
        assert_eq!(list.status.code(), Some(0), "{}", stderr(&list));
        assert_eq!(stdout(&list), "[]\n", "no implicit import");
        assert!(!cli_path.exists());
        let add = add_at(&isolated.config, None, Some(&prior));
        assert_eq!(add.status.code(), Some(0), "{}", stderr(&add));
        assert!(cli_path.exists(), "even the former override is ignored");
        let selected = isolated.config.join("selected/storage.sqlite");
        let add = add_at(&isolated.config, Some(&selected), Some(&prior));
        assert_eq!(add.status.code(), Some(0), "{}", stderr(&add));
        assert!(selected.exists(), "the new override takes precedence");
        let invalid = isolated.config.join("not-a-directory");
        fs::write(&invalid, b"blocked").expect("block chosen path");
        let add = add_at(
            &isolated.config,
            Some(&invalid.join("db.sqlite")),
            Some(&prior),
        );
        assert_eq!(add.status.code(), Some(1), "{}", stderr(&add));
        assert_eq!(fs::read(&prior).expect("source unchanged"), prior_before);
        assert_eq!(
            fs::read(&desktop).expect("desktop unchanged"),
            desktop_before
        );
    }

    fn import(isolated: &Isolated, source: &Path, destination: &Path) -> Output {
        isolated_command(&isolated.config)
            .env("OPENSCL4_DATABASE_PATH", destination)
            .arg("import-database")
            .arg(source)
            .output()
            .expect("run explicit import")
    }

    #[test]
    fn explicit_import_includes_committed_wal_and_preserves_every_database() {
        let isolated = Isolated::new();
        let source = isolated.config.join("openscq30/database.sqlite");
        let desktop = isolated.config.join("openscl4/database.sqlite");
        let dest = isolated.config.join("openscl4/cli/database.sqlite");
        drop(create_1x_db(&desktop, UNKNOWN_MAC));
        let desktop_before = fs::read(&desktop).expect("desktop bytes");
        let connection = create_1x_db(&source, DEMO_MAC);
        connection
            .execute_batch("PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0")
            .expect("WAL mode");
        connection
            .execute(
                "INSERT INTO paired_device(mac_address,model,is_demo) VALUES (?1,?2,0)",
                params![NEIGHBOR_MAC, A3953],
            )
            .expect("committed WAL device");
        connection.execute("INSERT INTO equalizer_profile(device_model,name,volume_adjustments) VALUES (?1,'Personal','[1,2,3]')", [A3954]).expect("committed WAL profile");
        let fields = r#"[{"settingId":"wearingDetection","value":{"type":"bool","value":true},"isEnabled":true},{"settingId":"futureSetting","value":{"type":"bool","value":false},"isEnabled":false},{"settingId":"futureSetting","value":{"type":"bool","value":true},"isEnabled":true}]"#;
        connection
            .execute(
                "INSERT INTO quick_preset(device_model,name,fields) VALUES (?1,'Daily',jsonb(?2))",
                params![A3954, fields],
            )
            .expect("committed WAL preset");
        let source_bytes = fs::read(&source).expect("source before import");
        let wal = source.with_file_name("database.sqlite-wal");
        let wal_before = fs::read(&wal).expect("commits still in WAL");
        assert!(!wal_before.is_empty());
        connection
            .execute_batch("BEGIN IMMEDIATE")
            .expect("start uncommitted source write");
        connection
            .execute(
                "INSERT INTO paired_device(mac_address,model,is_demo) VALUES (?1,?2,0)",
                params![UNKNOWN_MAC, A3953],
            )
            .expect("uncommitted source record");
        let import_output = import(&isolated, &source, &dest);
        assert_eq!(
            import_output.status.code(),
            Some(0),
            "{}",
            stderr(&import_output)
        );
        let imported = Connection::open(&dest).expect("open published snapshot");
        let data: Vec<(String, String, i64)> = imported
            .prepare("SELECT mac_address, model, is_demo FROM paired_device ORDER BY mac_address")
            .expect("prepare")
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .expect("rows")
            .collect::<Result<_, _>>()
            .expect("decode records");
        assert_eq!(
            data,
            vec![
                (DEMO_MAC.into(), A3954.into(), 1),
                (NEIGHBOR_MAC.into(), A3953.into(), 0)
            ]
        );
        let profile: (String, String, String) = imported
            .query_row(
                "SELECT device_model,name,volume_adjustments FROM equalizer_profile",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .expect("profile");
        assert_eq!(profile, (A3954.into(), "Personal".into(), "[1,2,3]".into()));
        let preset: (String, String, String) = imported
            .query_row(
                "SELECT device_model,name,json(fields) FROM quick_preset",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .expect("preset");
        assert_eq!(preset, (A3954.into(), "Daily".into(), fields.into()));
        assert_eq!(fs::read(&source).expect("source unchanged"), source_bytes);
        assert_eq!(fs::read(&wal).expect("source WAL unchanged"), wal_before);
        assert_eq!(
            fs::read(&desktop).expect("desktop unchanged"),
            desktop_before
        );
        connection
            .execute_batch("ROLLBACK")
            .expect("discard the uncommitted source write");
        drop(imported);
        // Real CLI can select the imported virtual device and update records.
        let settings = isolated_command(&isolated.config)
            .env("OPENSCL4_DATABASE_PATH", &dest)
            .args([
                "device",
                "--mac-address",
                DEMO_MAC,
                "list-settings",
                "--json",
            ])
            .output()
            .expect("imported device starts");
        assert_eq!(settings.status.code(), Some(0), "{}", stderr(&settings));
        let add = add_at(&isolated.config, Some(&dest), None);
        assert_eq!(add.status.code(), Some(0), "{}", stderr(&add));
        let edited = fs::read(&dest).expect("edited destination");
        let retry = import(&isolated, &source, &dest);
        assert_eq!(retry.status.code(), Some(1), "{}", stderr(&retry));
        assert!(stderr(&retry).contains("already exists"));
        assert_eq!(
            fs::read(&dest).expect("retry did not replace edits"),
            edited
        );
        assert_eq!(fs::read(&source).expect("source unchanged"), source_bytes);
        assert_eq!(
            fs::read(&desktop).expect("desktop unchanged"),
            desktop_before
        );
    }

    #[test]
    fn explicit_import_rejects_an_unreadable_profile_name_and_allows_retry() {
        let isolated = Isolated::new();
        let source = isolated.config.join("profiles.sqlite");
        let destination = isolated.config.join("cli/target.sqlite");
        let connection = create_1x_db(&source, DEMO_MAC);
        // SQLite accepts non-UTF-8 bytes in a STRICT TEXT column. CLI settings read the key as a string.
        connection
            .execute(
                "INSERT INTO equalizer_profile(device_model,name,volume_adjustments)
                 VALUES (?1,CAST(X'FF' AS TEXT),'[1,2,3]')",
                [A3954],
            )
            .expect("insert an unreadable profile name");
        let before = fs::read(&source).expect("source bytes");
        let refusal = import(&isolated, &source, &destination);
        assert_eq!(refusal.status.code(), Some(1), "{}", stderr(&refusal));
        assert!(stderr(&refusal).contains("invalid equalizer profile"));
        assert!(!destination.exists());
        assert_eq!(fs::read(&source).expect("source unchanged"), before);

        connection
            .execute("UPDATE equalizer_profile SET name='Дом'", [])
            .expect("correct the name");
        let retry = import(&isolated, &source, &destination);
        assert_eq!(retry.status.code(), Some(0), "{}", stderr(&retry));
    }

    #[test]
    fn explicit_import_refuses_a_device_key_that_lookup_cannot_match() {
        let isolated = Isolated::new();
        let source = isolated.config.join("devices.sqlite");
        let destination = isolated.config.join("cli/target.sqlite");
        let connection = create_1x_db(&source, "02:00:00:00:00:aa");
        let before = fs::read(&source).expect("source bytes");
        let refusal = import(&isolated, &source, &destination);
        assert_eq!(refusal.status.code(), Some(1), "{}", stderr(&refusal));
        assert!(stderr(&refusal).contains("invalid saved device record"));
        assert!(!destination.exists());
        assert_eq!(fs::read(&source).expect("source unchanged"), before);

        connection
            .execute(
                "UPDATE paired_device SET mac_address='02:00:00:00:00:AA'",
                [],
            )
            .expect("correct the key");
        let retry = import(&isolated, &source, &destination);
        assert_eq!(retry.status.code(), Some(0), "{}", stderr(&retry));
    }

    #[test]
    fn explicit_import_rejects_an_empty_setting_id_before_publication() {
        let isolated = Isolated::new();
        let source = isolated.config.join("invalid-preset.sqlite");
        let destination = isolated.config.join("fresh/target.sqlite");
        let connection = create_1x_db(&source, DEMO_MAC);
        let fields = r#"[{"settingId":"","value":{"type":"bool","value":true},"isEnabled":true}]"#;
        connection
            .execute(
                "INSERT INTO quick_preset(device_model,name,fields) VALUES (?1,'Broken',jsonb(?2))",
                params![A3954, fields],
            )
            .expect("a JSONB field that is structurally valid but semantically invalid");
        drop(connection);
        let before = fs::read(&source).expect("source bytes before import");
        let refusal = import(&isolated, &source, &destination);
        assert_eq!(refusal.status.code(), Some(1), "{}", stderr(&refusal));
        assert!(stderr(&refusal).contains("invalid quick preset"));
        assert!(
            !destination.exists(),
            "invalid data must never be published"
        );
        assert_eq!(fs::read(&source).expect("source unchanged"), before);
    }

    #[test]
    fn explicit_import_refuses_conflicts_damage_newer_schema_and_failed_writes() {
        let isolated = Isolated::new();
        let source = isolated.config.join("source.sqlite");
        drop(create_1x_db(&source, DEMO_MAC));
        let source_before = fs::read(&source).expect("source before");
        let same = import(&isolated, &source, &source);
        assert_eq!(same.status.code(), Some(1));
        assert!(stderr(&same).contains("different database files"));
        assert_eq!(fs::read(&source).expect("source unchanged"), source_before);
        let destination = isolated.config.join("destination.sqlite");
        drop(create_1x_db(&destination, NEIGHBOR_MAC));
        let existing = fs::read(&destination).expect("existing destination");
        let conflict = import(&isolated, &source, &destination);
        assert_eq!(conflict.status.code(), Some(1));
        assert!(stderr(&conflict).contains("already exists"));
        assert_eq!(
            fs::read(&destination).expect("destination unchanged"),
            existing
        );
        let blocked = isolated.config.join("blocked");
        fs::write(&blocked, b"not a directory").expect("block parent");
        let refusal = import(&isolated, &source, &blocked.join("database.sqlite"));
        assert_eq!(refusal.status.code(), Some(1));
        assert_eq!(
            fs::read(&blocked).expect("unchanged blocker"),
            b"not a directory"
        );
        let damaged = isolated.config.join("damaged.sqlite");
        fs::write(&damaged, b"not sqlite").expect("damage fixture");
        let newer = isolated.config.join("newer.sqlite");
        let connection = create_1x_db(&newer, DEMO_MAC);
        connection
            .execute_batch("PRAGMA user_version=999")
            .expect("future schema");
        drop(connection);
        let wrong_schema = isolated.config.join("wrong.sqlite");
        let connection = Connection::open(&wrong_schema).expect("wrong schema");
        connection
            .execute_batch("CREATE TABLE unrelated(x); PRAGMA user_version=1")
            .expect("wrong schema fixture");
        drop(connection);
        let bad_data = isolated.config.join("bad-data.sqlite");
        let connection = create_1x_db(&bad_data, DEMO_MAC);
        connection.execute("INSERT INTO equalizer_profile(device_model,name,volume_adjustments) VALUES (?1,'Broken','{}')",[A3954]).expect("malformed profile fixture");
        drop(connection);
        let fresh = isolated.config.join("fresh/target.sqlite");
        for (invalid, reason) in [
            (&damaged, "could not be backed up"),
            (&newer, "unsupported source database schema version"),
            (&wrong_schema, "schema does not match"),
            (&bad_data, "invalid equalizer profile"),
        ] {
            let before = fs::read(invalid).expect("invalid source bytes");
            let refusal = import(&isolated, invalid, &fresh);
            assert_eq!(refusal.status.code(), Some(1), "{}", stderr(&refusal));
            assert!(stderr(&refusal).contains(reason), "{}", stderr(&refusal));
            assert!(!fresh.exists(), "never publish a partially valid snapshot");
            assert_eq!(fs::read(invalid).expect("invalid source unchanged"), before);
        }
        let sidecar = fresh.with_file_name("target.sqlite-wal");
        fs::create_dir_all(fresh.parent().expect("parent")).expect("destination parent");
        fs::write(&sidecar, b"stale").expect("stale journal");
        let refusal = import(&isolated, &source, &fresh);
        assert_eq!(refusal.status.code(), Some(1));
        assert!(stderr(&refusal).contains("journal sidecar"));
        assert!(!fresh.exists());
        assert_eq!(fs::read(&sidecar).expect("sidecar unchanged"), b"stale");
        assert_eq!(fs::read(&source).expect("source unchanged"), source_before);
    }
}
