//! Contract tests for the user-facing device commands on the modular session.
//!
//! The commands select a saved device, open a [`openscl4_session::SessionHandle`]
//! and read or write through it. The saved devices used here are demonstration
//! devices, so every scenario runs headless on Windows and Linux: the model's
//! virtual responder serves the confirmed state and applies the writes.
//!
//! These tests cover the reproduced A3954 flow (connect, list settings, change a
//! readable value, restore it, read again in a fresh invocation) plus the model
//! and TWS differences of the families. The typed write results are unit-tested
//! at the executor boundary, where the virtual transport can lose the link
//! between a write and its confirmation.

#[cfg(test)]
mod tests {
    use std::{path::Path, process::Command};

    use serde_json::Value;
    use tempfile::tempdir;

    const A3954: &str = "SoundcoreA3954";
    const A3953: &str = "SoundcoreA3953";
    const A3031: &str = "SoundcoreA3031";
    const A3116: &str = "SoundcoreA3116";
    const A3004: &str = "SoundcoreA3004";
    const A3005: &str = "SoundcoreA3005";
    const A3033: &str = "SoundcoreA3033";
    const A3027: &str = "SoundcoreA3027";
    const A3028: &str = "SoundcoreA3028";
    const A3029: &str = "SoundcoreA3029";
    const A3030: &str = "SoundcoreA3030";
    const A3926: &str = "SoundcoreA3926";
    const A3930: &str = "SoundcoreA3930";
    const A3944: &str = "SoundcoreA3944";
    const A3949: &str = "SoundcoreA3949";
    const A3909: &str = "SoundcoreA3909";
    const A3951: &str = "SoundcoreA3951";
    const A3955: &str = "SoundcoreA3955";
    const A3959: &str = "SoundcoreA3959";
    const D1301: &str = "SoundcoreD1301";
    const A3035: &str = "SoundcoreA3035";
    const A3062: &str = "SoundcoreA3062";
    const A3330: &str = "SoundcoreA3330";
    const A3876: &str = "SoundcoreA3876";
    const D1101: &str = "SoundcoreD1101";
    const A3936: &str = "SoundcoreA3936";
    const A3388: &str = "SoundcoreA3388";
    const A3948: &str = "SoundcoreA3948";
    const A3040: &str = "SoundcoreA3040";
    const A3931: &str = "SoundcoreA3931";
    const A3935: &str = "SoundcoreA3935";
    const A3945: &str = "SoundcoreA3945";
    const A3933: &str = "SoundcoreA3933";
    const A3939: &str = "SoundcoreA3939";
    const A3968: &str = "SoundcoreA3968";
    const A3952: &str = "SoundcoreA3952";
    const A3947: &str = "SoundcoreA3947";
    const A3957: &str = "SoundcoreA3957";
    const D1202: &str = "SoundcoreD1202";
    const D1202C: &str = "SoundcoreD1202C";

    fn cli(dir: &Path) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_openscl4-cli"));
        cmd.env("XDG_CONFIG_HOME", dir);
        // `dirs` ignores XDG_CONFIG_HOME on Windows, so isolate the Windows dirs too.
        cmd.env("APPDATA", dir);
        cmd.env("LOCALAPPDATA", dir);
        cmd.env("OPENSCL4_DATABASE_PATH", dir.join("database.sqlite"));
        cmd
    }

    fn run(dir: &Path, args: &[&str]) -> std::process::Output {
        cli(dir).args(args).output().expect("run the CLI")
    }

    #[test]
    fn the_equalizer_example_in_setting_help_runs_on_a_demo_device() {
        let dir = tempdir().unwrap();
        let mac = add_demo(dir.path(), A3954);
        let command = ["device", "--mac-address", &mac, "setting"];
        let help = cli(dir.path())
            .args(command)
            .arg("--help")
            .output()
            .unwrap();
        assert!(help.status.success());
        let help = String::from_utf8(help.stdout).unwrap();
        let example = help
            .split('`')
            .find(|part| part.starts_with("--set") && part.contains("volumeAdjustments"))
            .expect("an equalizer example in setting --help");
        let result = cli(dir.path())
            .args(command)
            .args(example.split_whitespace())
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(
            String::from_utf8_lossy(&result.stdout)
                .contains("volumeAdjustments: applied (I16Vec([-40, -30, -20, -10, 0, 1, 2, 3]))")
        );
    }

    /// Inserts a raw equalizer-profile row the legacy storage still accepts.
    ///
    /// A row can carry an old band count or malformed JSON; both are reproduced
    /// here because the public CLI never writes either form.
    fn insert_profile_row(dir: &Path, model: &str, name: &str, volume_adjustments: &str) {
        let database =
            rusqlite::Connection::open(dir.join("database.sqlite")).expect("open the CLI database");
        database
            .execute(
                "INSERT INTO equalizer_profile (device_model, name, volume_adjustments) \
                 VALUES (?1, ?2, ?3)",
                rusqlite::params![model, name, volume_adjustments],
            )
            .expect("insert the equalizer profile row");
    }

    fn insert_legacy_profile(dir: &Path, model: &str, name: &str, values: &[i16]) {
        insert_profile_row(
            dir,
            model,
            name,
            &serde_json::to_string(values).expect("serialize the legacy curve"),
        );
    }

    fn add_demo(dir: &Path, model: &str) -> String {
        let mac = match model {
            A3954 => "00:00:00:00:00:00",
            A3953 => "00:00:00:00:00:01",
            A3031 => "00:00:00:00:00:02",
            A3116 => "00:00:00:00:00:03",
            A3949 => "00:00:00:00:00:04",
            A3909 => "00:00:00:00:00:05",
            A3951 => "00:00:00:00:00:06",
            D1301 => "00:00:00:00:00:07",
            A3035 => "00:00:00:00:00:08",
            A3330 => "00:00:00:00:00:09",
            A3876 => "00:00:00:00:00:0a",
            A3936 => "00:00:00:00:00:0b",
            A3959 => "00:00:00:00:00:0c",
            A3955 => "00:00:00:00:00:0d",
            A3004 => "00:00:00:00:00:0e",
            A3005 => "00:00:00:00:00:0f",
            A3033 => "00:00:00:00:00:10",
            A3027 => "00:00:00:00:00:11",
            A3028 => "00:00:00:00:00:12",
            A3029 => "00:00:00:00:00:13",
            A3030 => "00:00:00:00:00:14",
            A3926 => "00:00:00:00:00:15",
            A3930 => "00:00:00:00:00:16",
            A3944 => "00:00:00:00:00:17",
            A3388 => "00:00:00:00:00:18",
            A3948 => "00:00:00:00:00:19",
            A3040 => "00:00:00:00:00:1a",
            A3931 => "00:00:00:00:00:1b",
            A3935 => "00:00:00:00:00:1c",
            A3945 => "00:00:00:00:00:1d",
            A3062 => "00:00:00:00:00:1e",
            D1101 => "00:00:00:00:00:1f",
            A3933 => "00:00:00:00:00:20",
            A3939 => "00:00:00:00:00:21",
            A3968 => "00:00:00:00:00:22",
            A3952 => "00:00:00:00:00:23",
            A3947 => "00:00:00:00:00:24",
            A3957 => "00:00:00:00:00:25",
            D1202 => "00:00:00:00:00:26",
            D1202C => "00:00:00:00:00:27",
            _ => panic!("the test has no address for {model}"),
        };
        let output = run(
            dir,
            &[
                "paired-devices",
                "add",
                "--mac-address",
                mac,
                "--model",
                model,
                "--demo",
            ],
        );
        assert!(
            output.status.success(),
            "pairing failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        mac.to_owned()
    }

    fn list_settings(dir: &Path, mac: &str, extra: &[&str]) -> Value {
        let mut args = vec![
            "device",
            "--mac-address",
            mac,
            "list-settings",
            "--json",
            "--no-categories",
        ];
        args.extend_from_slice(extra);
        let output = run(dir, &args);
        assert!(
            output.status.success(),
            "list-settings failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).expect("list-settings is JSON")
    }

    fn setting_ids(settings: &Value) -> Vec<&str> {
        settings
            .as_object()
            .expect("no-categories output is an object")
            .keys()
            .map(String::as_str)
            .collect()
    }

    /// The JSON `value` envelope one `--get` reports.
    fn get_setting_json(dir: &Path, mac: &str, setting_id: &str) -> Value {
        let output = run(
            dir,
            &[
                "device",
                "--mac-address",
                mac,
                "setting",
                "--json",
                "--get",
                setting_id,
            ],
        );
        assert!(
            output.status.success(),
            "--get {setting_id} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let values: Value = serde_json::from_slice(&output.stdout).expect("--get --json is JSON");
        values
            .as_array()
            .and_then(|values| values.first())
            .map(|reported| reported["value"].clone())
            .expect("one reported value")
    }

    /// Runs one `setting --json` invocation with the given writes and reads, asserts every write was
    /// confirmed by the session and returns the reported values in read order.
    fn write_and_read_back(dir: &Path, mac: &str, writes: &[&str], reads: &[&str]) -> Vec<Value> {
        let mut args = vec!["device", "--mac-address", mac, "setting", "--json"];
        for write in writes {
            args.push("--set");
            args.push(write);
        }
        for read in reads {
            args.push("--get");
            args.push(read);
        }
        let output = run(dir, &args);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.success(),
            "the settings cycle failed: {stderr}"
        );
        for write in writes {
            let id = write.split('=').next().expect("a setting id");
            assert!(
                stderr.contains(&format!("{id}: applied (")),
                "{id} was not confirmed: {stderr}"
            );
        }
        let values: Value = serde_json::from_slice(&output.stdout).expect("the reads are JSON");
        values
            .as_array()
            .expect("one reported value per read")
            .clone()
    }

    /// Asserts the reported reads carry the expected values in order.
    fn assert_reported(values: &[Value], expected: &[(&str, Value)]) {
        assert_eq!(expected.len(), values.len(), "one reported value per read");
        for (index, (id, value)) in expected.iter().enumerate() {
            assert_eq!(values[index]["settingId"], *id, "read {index}");
            assert_eq!(values[index]["value"], *value, "{id}");
        }
    }

    #[test]
    fn virtual_a3954_lists_the_settings_of_the_confirmed_session_state() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3954);

        let output = run(
            dir.path(),
            &["device", "--mac-address", &mac, "list-settings", "--json"],
        );
        assert!(output.status.success());
        let categories: Value =
            serde_json::from_slice(&output.stdout).expect("categorized list-settings is JSON");
        let categories = categories.as_array().expect("category array");
        assert!(
            categories
                .iter()
                .any(|category| category["categoryId"] == "soundModes"),
            "the JSON keeps the category envelope"
        );

        let settings = list_settings(dir.path(), &mac, &[]);
        let ids = setting_ids(&settings);
        for expected in [
            "ambientSoundMode",
            "volumeAdjustments",
            "wearingDetection",
            "ldac",
            "autoPowerOff",
            "spatialAudio",
            "firmwareVersionLeft",
            "batteryLevelLeft",
        ] {
            assert!(ids.contains(&expected), "{expected} should be listed");
        }
        // The equalizer entry keeps the legacy JSON shape and exposes the visible
        // bands of the measured curve.
        let equalizer = &settings["volumeAdjustments"];
        assert_eq!(equalizer["type"], "equalizer");
        assert_eq!(equalizer["setting"]["fractionDigits"], 1);
        assert_eq!(
            equalizer["setting"]["bandHz"].as_array().map(Vec::len),
            Some(8)
        );
        // Identifiers the privacy decision reserves are never published.
        for reserved in ["serialNumber", "caseSerialNumber"] {
            assert!(!ids.contains(&reserved), "{reserved} must not be exposed");
        }
        // The alarm entries belong to the model whose session reads the alarm
        // list; every other model has no alarms to create or edit.
        assert!(
            !ids.contains(&"createAlarm"),
            "a model without an alarm report must not list createAlarm"
        );
        let stdout = String::from_utf8_lossy(&output.stdout).to_ascii_lowercase();
        assert!(!stdout.contains("00:00:00:00:00:00"), "the MAC leaked");
    }

    #[test]
    fn list_settings_keeps_the_human_readable_contract() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3954);
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "list-settings",
                "--no-categories",
            ],
        );
        assert!(output.status.success());
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("ambientSoundMode: select ("));
        assert!(stdout.contains("wearingDetection: toggle"));
        assert!(stdout.contains("firmwareVersionLeft: information (read only)"));
    }

    #[test]
    fn a3954_write_and_restore_are_confirmed_by_fresh_reads() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3954);
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                // A readable mode, a readable toggle and the equalizer all go
                // through the session command, and every result is confirmed by
                // a fresh device read.
                "--set",
                "ambientSoundMode=Normal",
                "--set",
                "wearingDetection=true",
                "--set",
                "volumeAdjustments=10,-20,30,-40,50,-60,70,-80",
                "--get",
                "wearingDetection",
                // Restore the reference values of the virtual Liberty 4 Pro.
                "--set",
                "wearingDetection=false",
                "--set",
                "volumeAdjustments=18,8,0,0,0,0,0,0",
                "--set",
                "ambientSoundMode=NoiseCanceling",
                "--get",
                "ambientSoundMode",
            ],
        );
        assert!(
            output.status.success(),
            "write cycle failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("ambientSoundMode: applied (String(\"Normal\"))"));
        assert!(stdout.contains("wearingDetection: applied (Bool(true))"));
        assert!(stdout.contains("wearingDetection: applied (Bool(false))"));
        assert!(
            stdout.contains(
                "volumeAdjustments: applied (I16Vec([10, -20, 30, -40, 50, -60, 70, -80]))"
            )
        );
        assert!(stdout.contains("ambientSoundMode: applied (String(\"NoiseCanceling\"))"));
        // The get after the writes reports the confirmed values.
        assert!(stdout.contains("true"));
        assert!(stdout.contains("NoiseCanceling"));

        // A new invocation opens a new connection and reads the device again; it
        // must not reuse the previous session's confirmed value.
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--get",
                "wearingDetection",
            ],
        );
        assert!(output.status.success());
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains("false"),
            "the fresh read should report the virtual reference value: {stdout}"
        );
    }

    /// The modular catalog lists every setting the confirmed A3954 state carries: the whole
    /// `demoSettings` capability set of the parity matrix, except the identifiers the privacy
    /// decision reserves and the preset table the core does not have.
    #[test]
    fn virtual_a3954_lists_the_capabilities_of_every_confirmed_module() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3954);

        let settings = list_settings(dir.path(), &mac, &[]);
        let ids = setting_ids(&settings);
        for expected in [
            // information
            "batteryLevelLeft",
            "batteryLevelRight",
            "caseBatteryLevel",
            "firmwareVersionLeft",
            "firmwareVersionRight",
            "caseFirmwareVersion",
            "twsStatus",
            "airPressure",
            // sound modes and equalizer
            "ambientSoundMode",
            "normalModeInCycle",
            "transparencyModeInCycle",
            "noiseCancelingModeInCycle",
            "manualNoiseCanceling",
            "customEqualizerProfile",
            "volumeAdjustments",
            "importCustomEqualizerProfiles",
            "exportCustomEqualizerProfiles",
            "exportCustomEqualizerProfilesOutput",
            // buttons and the acknowledged reset
            "leftSinglePress",
            "rightSinglePress",
            "leftDoublePress",
            "rightDoublePress",
            "leftTriplePress",
            "rightTriplePress",
            "leftLongPress",
            "rightLongPress",
            "leftSlideUp",
            "rightSlideUp",
            "leftSlideDown",
            "rightSlideDown",
            "resetButtonsToDefault",
            // case, connections and effects
            "atmospheric",
            "remoteCamera",
            "findDevice",
            "caseSpatialAudio",
            "caseLanguage",
            "dualConnections",
            "ldac",
            "spatialAudio",
            "spatialAudioMode",
            "spatialAudioMusicMode",
            // comfort and power
            "limitHighVolume",
            "limitHighVolumeDbLimit",
            "limitHighVolumeRefreshRate",
            "wearingDetection",
            "soundLeakCompensation",
            "easyChat",
            "easyChatWaitTime",
            "lowBatteryPrompt",
            "autoPowerOff",
        ] {
            assert!(
                ids.contains(&expected),
                "{expected} should be listed by the A3954 catalog"
            );
        }
    }

    /// The information entries report the confirmed virtual Liberty 4 Pro state, not a placeholder.
    #[test]
    fn virtual_a3954_reads_the_confirmed_information_rows() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3954);

        let values = write_and_read_back(
            dir.path(),
            &mac,
            &[],
            &[
                "batteryLevelLeft",
                "batteryLevelRight",
                "caseBatteryLevel",
                "firmwareVersionLeft",
                "firmwareVersionRight",
                "caseFirmwareVersion",
                "twsStatus",
                "airPressure",
            ],
        );
        assert_reported(
            &values,
            &[
                (
                    "batteryLevelLeft",
                    serde_json::json!({"type": "string", "value": "96%"}),
                ),
                (
                    "batteryLevelRight",
                    serde_json::json!({"type": "string", "value": "98%"}),
                ),
                (
                    "caseBatteryLevel",
                    serde_json::json!({"type": "string", "value": "100%"}),
                ),
                (
                    "firmwareVersionLeft",
                    serde_json::json!({"type": "string", "value": "04.29"}),
                ),
                (
                    "firmwareVersionRight",
                    serde_json::json!({"type": "string", "value": "04.29"}),
                ),
                (
                    "caseFirmwareVersion",
                    serde_json::json!({"type": "string", "value": "01.58"}),
                ),
                (
                    "twsStatus",
                    serde_json::json!({"type": "string", "value": "Connected"}),
                ),
                (
                    "airPressure",
                    serde_json::json!({"type": "string", "value": "0.98"}),
                ),
            ],
        );
    }

    /// A battery read keeps the percentage the CLI printed before the raw fractions were exposed.
    #[test]
    fn a_battery_read_keeps_the_human_readable_percentage() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3954);
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--get",
                "batteryLevelLeft",
            ],
        );
        assert!(
            output.status.success(),
            "the battery read failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains("batteryLevelLeft\t96%"),
            "the CLI keeps the percentage: {stdout}"
        );
        assert!(
            !stdout.contains("96/100"),
            "the raw fraction stays internal: {stdout}"
        );
    }

    /// The comfort and power settings of the matrix write through the one session and are
    /// confirmed by a fresh read, not echoed back.
    #[test]
    fn a3954_comfort_and_power_settings_write_and_confirm() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3954);

        let values = write_and_read_back(
            dir.path(),
            &mac,
            &[
                "limitHighVolume=true",
                "limitHighVolumeDbLimit=85",
                "limitHighVolumeRefreshRate=10s",
                "easyChat=true",
                "easyChatWaitTime=10s",
                "soundLeakCompensation=true",
                "lowBatteryPrompt=false",
            ],
            &[
                "limitHighVolume",
                "limitHighVolumeDbLimit",
                "limitHighVolumeRefreshRate",
                "easyChat",
                "easyChatWaitTime",
                "soundLeakCompensation",
                "lowBatteryPrompt",
            ],
        );
        assert_reported(
            &values,
            &[
                (
                    "limitHighVolume",
                    serde_json::json!({"type": "bool", "value": true}),
                ),
                (
                    "limitHighVolumeDbLimit",
                    serde_json::json!({"type": "i32", "value": 85}),
                ),
                (
                    "limitHighVolumeRefreshRate",
                    serde_json::json!({"type": "string", "value": "10s"}),
                ),
                (
                    "easyChat",
                    serde_json::json!({"type": "bool", "value": true}),
                ),
                (
                    "easyChatWaitTime",
                    serde_json::json!({"type": "string", "value": "10s"}),
                ),
                (
                    "soundLeakCompensation",
                    serde_json::json!({"type": "bool", "value": true}),
                ),
                (
                    "lowBatteryPrompt",
                    serde_json::json!({"type": "bool", "value": false}),
                ),
            ],
        );
    }

    /// The case features, the prompt language and multipoint write through the one session and
    /// are confirmed by a fresh read.
    #[test]
    fn a3954_case_features_language_and_connections_write_and_confirm() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3954);

        let values = write_and_read_back(
            dir.path(),
            &mac,
            &[
                "atmospheric=true",
                "remoteCamera=true",
                "findDevice=false",
                "caseSpatialAudio=true",
                "caseLanguage=Japanese",
                "dualConnections=false",
            ],
            &[
                "atmospheric",
                "remoteCamera",
                "findDevice",
                "caseSpatialAudio",
                "caseLanguage",
                "dualConnections",
            ],
        );
        assert_reported(
            &values,
            &[
                (
                    "atmospheric",
                    serde_json::json!({"type": "bool", "value": true}),
                ),
                (
                    "remoteCamera",
                    serde_json::json!({"type": "bool", "value": true}),
                ),
                (
                    "findDevice",
                    serde_json::json!({"type": "bool", "value": false}),
                ),
                (
                    "caseSpatialAudio",
                    serde_json::json!({"type": "bool", "value": true}),
                ),
                (
                    "caseLanguage",
                    serde_json::json!({"type": "string", "value": "Japanese"}),
                ),
                (
                    "dualConnections",
                    serde_json::json!({"type": "bool", "value": false}),
                ),
            ],
        );
    }

    /// The spatial-audio selector and its stage write through the one session and are confirmed.
    #[test]
    fn a3954_spatial_audio_writes_and_confirms() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3954);

        let values = write_and_read_back(
            dir.path(),
            &mac,
            &[
                "spatialAudio=true",
                "spatialAudioMode=Podcast",
                "spatialAudioMusicMode=HeadTracking",
            ],
            &["spatialAudio", "spatialAudioMode", "spatialAudioMusicMode"],
        );
        assert_reported(
            &values,
            &[
                (
                    "spatialAudio",
                    serde_json::json!({"type": "bool", "value": true}),
                ),
                (
                    "spatialAudioMode",
                    serde_json::json!({"type": "string", "value": "Podcast"}),
                ),
                (
                    "spatialAudioMusicMode",
                    serde_json::json!({"type": "string", "value": "HeadTracking"}),
                ),
            ],
        );
    }

    /// Every reported gesture and the ambient-mode cycle write through the one session and are
    /// confirmed by a fresh read; the reset is a typed acknowledged action.
    #[test]
    fn a3954_buttons_and_ambient_mode_cycle_write_and_confirm() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3954);

        let values = write_and_read_back(
            dir.path(),
            &mac,
            &[
                "normalModeInCycle=true",
                "transparencyModeInCycle=false",
                "noiseCancelingModeInCycle=false",
                "leftSinglePress=VolumeUp",
                "rightSinglePress=VolumeDown",
                "leftDoublePress=NextSong",
                "rightDoublePress=PreviousSong",
                "leftTriplePress=PlayPause",
                "rightTriplePress=VoiceAssistant",
                "leftLongPress=VolumeUp",
                "rightLongPress=VolumeDown",
                "leftSlideUp=VolumeUp",
                "rightSlideUp=VolumeUp",
                "leftSlideDown=VolumeDown",
                "rightSlideDown=VolumeDown",
            ],
            &[
                "normalModeInCycle",
                "transparencyModeInCycle",
                "noiseCancelingModeInCycle",
                "leftSinglePress",
                "rightSinglePress",
                "leftDoublePress",
                "rightDoublePress",
                "leftTriplePress",
                "rightTriplePress",
                "leftLongPress",
                "rightLongPress",
                "leftSlideUp",
                "rightSlideUp",
                "leftSlideDown",
                "rightSlideDown",
            ],
        );
        assert_reported(
            &values,
            &[
                (
                    "normalModeInCycle",
                    serde_json::json!({"type": "bool", "value": true}),
                ),
                (
                    "transparencyModeInCycle",
                    serde_json::json!({"type": "bool", "value": false}),
                ),
                (
                    "noiseCancelingModeInCycle",
                    serde_json::json!({"type": "bool", "value": false}),
                ),
                (
                    "leftSinglePress",
                    serde_json::json!({"type": "optionalString", "value": "VolumeUp"}),
                ),
                (
                    "rightSinglePress",
                    serde_json::json!({"type": "optionalString", "value": "VolumeDown"}),
                ),
                (
                    "leftDoublePress",
                    serde_json::json!({"type": "optionalString", "value": "NextSong"}),
                ),
                (
                    "rightDoublePress",
                    serde_json::json!({"type": "optionalString", "value": "PreviousSong"}),
                ),
                (
                    "leftTriplePress",
                    serde_json::json!({"type": "optionalString", "value": "PlayPause"}),
                ),
                (
                    "rightTriplePress",
                    serde_json::json!({"type": "optionalString", "value": "VoiceAssistant"}),
                ),
                (
                    "leftLongPress",
                    serde_json::json!({"type": "optionalString", "value": "VolumeUp"}),
                ),
                (
                    "rightLongPress",
                    serde_json::json!({"type": "optionalString", "value": "VolumeDown"}),
                ),
                (
                    "leftSlideUp",
                    serde_json::json!({"type": "optionalString", "value": "VolumeUp"}),
                ),
                (
                    "rightSlideUp",
                    serde_json::json!({"type": "optionalString", "value": "VolumeUp"}),
                ),
                (
                    "leftSlideDown",
                    serde_json::json!({"type": "optionalString", "value": "VolumeDown"}),
                ),
                (
                    "rightSlideDown",
                    serde_json::json!({"type": "optionalString", "value": "VolumeDown"}),
                ),
            ],
        );

        // The reset is acknowledgement-only: the session accepts it and the next state reports
        // the defaults, so the command has no value to get back.
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "resetButtonsToDefault=true",
            ],
        );
        assert!(
            output.status.success(),
            "the reset failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            String::from_utf8_lossy(&output.stdout)
                .contains("resetButtonsToDefault: accepted (acknowledged)"),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
    }

    #[test]
    fn an_unsupported_setting_result_is_typed_and_distinct_from_an_unconfirmed_write() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3954);

        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "serialNumber=0123456789ABCDEF",
            ],
        );
        assert_eq!(output.status.code(), Some(1));
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains("unsupported setting for A3954"),
            "the unsupported setting is reported as such: {stdout}"
        );
        assert!(
            !stderr.contains("unconfirmed"),
            "an unsupported setting is not an unconfirmed write: {stderr}"
        );
        assert!(
            !stdout.contains("applied"),
            "no frame should be sent for a setting the session does not expose"
        );

        // Reading the same reserved identifier is refused with the legacy wording.
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--get",
                "serialNumber",
            ],
        );
        assert_eq!(output.status.code(), Some(1));
        assert!(
            String::from_utf8_lossy(&output.stderr)
                .contains("does not use setting id serialNumber")
        );
    }

    #[test]
    fn setting_json_keeps_stdout_parseable_and_reports_the_write_on_stderr() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3954);
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--json",
                "--set",
                "ldac=false",
                "--get",
                "ldac",
            ],
        );
        assert!(output.status.success());
        let values: Value = serde_json::from_slice(&output.stdout).expect("stdout is valid JSON");
        assert_eq!(values[0]["settingId"], "ldac");
        assert_eq!(values[0]["value"]["type"], "bool");
        assert_eq!(values[0]["value"]["value"], false);
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("ldac: applied (Bool(false))"),
            "the write result is kept off stdout in JSON mode"
        );
    }

    #[test]
    fn family_models_expose_the_settings_their_state_reports() {
        let dir = tempdir().expect("temporary directory");
        let a3953 = add_demo(dir.path(), A3953);
        let a3031 = add_demo(dir.path(), A3031);

        let liberty = list_settings(dir.path(), &a3953, &[]);
        let liberty_ids = setting_ids(&liberty);
        for expected in [
            "spatialAudio",
            "pressSensitivity",
            "windNoiseSuppression",
            "wearingTone",
            "ambientSoundPrompt",
            "caseBatteryLevel",
        ] {
            assert!(
                liberty_ids.contains(&expected),
                "Liberty 4 should expose {expected}"
            );
        }
        for absent in ["touchTone", "caseLanguage", "easyChat"] {
            assert!(
                !liberty_ids.contains(&absent),
                "Liberty 4 should not expose {absent}"
            );
        }
        assert_eq!(
            liberty["volumeAdjustments"]["type"], "equalizer",
            "the Liberty family keeps the equalizer write"
        );

        let vortex = list_settings(dir.path(), &a3031, &[]);
        let vortex_ids = setting_ids(&vortex);
        for expected in ["touchTone", "autoPowerOff", "hostDevice"] {
            assert!(
                vortex_ids.contains(&expected),
                "the Vortex state should expose {expected}"
            );
        }
        for absent in ["spatialAudio", "pressSensitivity", "caseLanguage"] {
            assert!(
                !vortex_ids.contains(&absent),
                "the Vortex state should not expose {absent}"
            );
        }
    }

    #[test]
    fn an_unknown_saved_device_is_a_typed_selection_error() {
        let dir = tempdir().expect("temporary directory");
        add_demo(dir.path(), A3954);
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                "00:00:00:00:00:0f",
                "list-settings",
            ],
        );
        assert_eq!(output.status.code(), Some(1));
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("not saved"),
            "an unsaved address is refused before opening a link"
        );
    }

    #[test]
    fn a3116_auto_power_off_uses_the_legacy_interval_identifiers() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3116);

        // The A3116 has its own 5/10/30/60-minute table and no disabling value;
        // the identifiers are the legacy CLI options.
        let settings = list_settings(dir.path(), &mac, &[]);
        assert_eq!(
            settings["autoPowerOff"]["setting"]["options"],
            serde_json::json!(["FiveMinutes", "TenMinutes", "ThirtyMintes", "SixtyMinutes"])
        );
        assert_eq!(
            settings["autoPowerOff"]["setting"]["localizedOptions"],
            serde_json::json!(["5 minutes", "10 minutes", "30 minutes", "60 minutes"])
        );

        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "autoPowerOff=SixtyMinutes",
                "--get",
                "autoPowerOff",
            ],
        );
        assert!(
            output.status.success(),
            "A3116 auto power off failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains("autoPowerOff: applied (String(\"SixtyMinutes\"))"),
            "{stdout}"
        );
        assert!(stdout.contains("SixtyMinutes"), "{stdout}");

        // The legacy 120m label does not exist on this model.
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "autoPowerOff=120m",
            ],
        );
        assert_eq!(output.status.code(), Some(1));
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("not a valid option"),
            "120m must not be accepted as a 60-minute index"
        );
    }

    #[test]
    fn a3116_equalizer_presets_and_the_custom_curve_keep_the_legacy_scale() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3116);

        let settings = list_settings(dir.path(), &mac, &[]);
        assert_eq!(
            settings["presetEqualizerProfile"]["setting"]["options"],
            serde_json::json!(["BassUp", "BassOff", "Voice", "Heavy", "Classic", "Original"]),
            "the six legacy factory presets in their wire order"
        );
        assert_eq!(settings["presetEqualizerProfile"]["type"], "optionalSelect");
        // The Motion+ keeps whole decibels from -6 to 6, not tenths.
        assert_eq!(settings["volumeAdjustments"]["setting"]["min"], -6);
        assert_eq!(settings["volumeAdjustments"]["setting"]["max"], 6);
        assert_eq!(
            settings["volumeAdjustments"]["setting"]["fractionDigits"],
            0
        );
        assert_eq!(
            settings["volumeAdjustments"]["setting"]["bandHz"]
                .as_array()
                .map(Vec::len),
            Some(9)
        );
        assert_eq!(
            get_setting_json(dir.path(), &mac, "volumeAdjustments"),
            serde_json::json!({"type": "i16Vec", "value": [0, 1, 2, 3, 4, 0, -1, -2, -3]}),
            "the reference curve is reported in whole decibels"
        );

        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "presetEqualizerProfile=BassUp",
                "--get",
                "presetEqualizerProfile",
                "--set",
                "volumeAdjustments=6,-6,5,-5,4,-4,3,-3,2",
                "--get",
                "volumeAdjustments",
            ],
        );
        assert!(
            output.status.success(),
            "the Motion+ equalizer writes failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains("presetEqualizerProfile: applied (OptionalString(Some(\"BassUp\")))"),
            "{stdout}"
        );
        assert!(
            stdout.contains("volumeAdjustments: applied (I16Vec([6, -6, 5, -5, 4, -4, 3, -3, 2]))"),
            "{stdout}"
        );
        assert!(stdout.contains("BassUp"), "{stdout}");
        assert!(
            stdout.contains("[6, -6, 5, -5, 4, -4, 3, -3, 2]"),
            "{stdout}"
        );

        // Values outside the whole-decibel range are refused before transmission.
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "volumeAdjustments=7,0,0,0,0,0,0,0,0",
            ],
        );
        assert_eq!(output.status.code(), Some(1));
        assert!(
            String::from_utf8_lossy(&output.stderr)
                .contains("80 Hz band value 7 is outside of expected range -6 to 6"),
            "an out-of-range band is a typed refusal"
        );
        assert!(
            !String::from_utf8_lossy(&output.stdout).contains("applied"),
            "a refused curve must not be applied"
        );

        // A preset name outside the six-entry table is refused as well.
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "presetEqualizerProfile=SoundcoreSignature",
            ],
        );
        assert_eq!(output.status.code(), Some(1));
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("not a valid option"),
            "an unknown preset name is a parse refusal"
        );
    }

    #[test]
    fn a3949_factory_preset_is_confirmed_and_the_custom_curve_is_unavailable() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3949);

        let settings = list_settings(dir.path(), &mac, &[]);
        assert_eq!(
            settings["presetEqualizerProfile"]["setting"]["options"]
                .as_array()
                .map(Vec::len),
            Some(22)
        );

        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "presetEqualizerProfile=Piano",
                "--get",
                "presetEqualizerProfile",
            ],
        );
        assert!(
            output.status.success(),
            "factory preset failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains("presetEqualizerProfile: applied (OptionalString(Some(\"Piano\")))"),
            "{stdout}"
        );
        assert!(stdout.contains("Piano"), "{stdout}");

        // The A3949 has no custom preset, so its curve write is refused before
        // transmission.
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "volumeAdjustments=10,10,10,10,10,10,10,10",
            ],
        );
        assert_eq!(output.status.code(), Some(1));
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stdout.contains("unsupported setting for A3949"), "{stdout}");
        assert!(!stdout.contains("applied"), "{stdout}");
        assert!(stderr.contains("unsupported setting for A3949"), "{stderr}");
        assert!(!stderr.contains("unconfirmed"), "{stderr}");
    }

    #[test]
    fn a3959_reports_the_wind_detection_and_adaptive_sensitivity_reads() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3959);

        let settings = list_settings(dir.path(), &mac, &[]);
        for expected in [
            "manualNoiseCanceling",
            "windNoiseSuppression",
            "windNoiseDetected",
            "adaptiveNoiseCancelingSensitivityLevel",
        ] {
            assert!(
                setting_ids(&settings).contains(&expected),
                "{expected} should be listed"
            );
        }
        assert_eq!(settings["windNoiseDetected"]["type"], "information");
        assert_eq!(
            settings["adaptiveNoiseCancelingSensitivityLevel"]["setting"]["start"],
            0
        );
        assert_eq!(
            settings["adaptiveNoiseCancelingSensitivityLevel"]["setting"]["end"],
            10
        );
        assert_eq!(
            get_setting_json(dir.path(), &mac, "windNoiseDetected"),
            serde_json::json!({"type": "string", "value": "false"})
        );
        assert_eq!(
            get_setting_json(dir.path(), &mac, "adaptiveNoiseCancelingSensitivityLevel"),
            serde_json::json!({"type": "i32", "value": 255}),
            "the derived reference state reports its unmasked sensitivity byte"
        );
        assert_eq!(
            get_setting_json(dir.path(), &mac, "manualNoiseCanceling"),
            serde_json::json!({"type": "i32", "value": 5})
        );
    }

    #[test]
    fn a3959_exposes_the_noise_canceling_mode_multi_scene_and_adaptive_reads() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3959);

        let settings = list_settings(dir.path(), &mac, &[]);
        for expected in [
            "noiseCancelingMode",
            "multiSceneNoiseCanceling",
            "adaptiveNoiseCanceling",
        ] {
            assert!(
                setting_ids(&settings).contains(&expected),
                "{expected} should be listed"
            );
        }
        assert_eq!(settings["noiseCancelingMode"]["type"], "select");
        assert_eq!(
            settings["noiseCancelingMode"]["setting"]["options"],
            serde_json::json!(["Manual", "Adaptive", "MultiScene"]),
            "the legacy automation-mode names and order"
        );
        assert_eq!(
            settings["multiSceneNoiseCanceling"]["setting"]["options"],
            serde_json::json!(["Transport", "Outdoor", "Indoor"]),
            "the legacy multi-scene names and order"
        );
        assert_eq!(settings["adaptiveNoiseCanceling"]["type"], "information");

        assert_eq!(
            get_setting_json(dir.path(), &mac, "noiseCancelingMode"),
            serde_json::json!({"type": "string", "value": "Manual"})
        );
        assert_eq!(
            get_setting_json(dir.path(), &mac, "multiSceneNoiseCanceling"),
            serde_json::json!({"type": "string", "value": "Outdoor"})
        );
        assert_eq!(
            get_setting_json(dir.path(), &mac, "adaptiveNoiseCanceling"),
            serde_json::json!({"type": "string", "value": "5/5"}),
            "the legacy `{{strength}}/5` information value"
        );
    }

    #[test]
    fn a3959_anc_mode_and_multi_scene_writes_are_confirmed_by_json_reads() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3959);

        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--json",
                "--set",
                "noiseCancelingMode=Adaptive",
                "--get",
                "noiseCancelingMode",
                "--set",
                "multiSceneNoiseCanceling=Indoor",
                "--get",
                "multiSceneNoiseCanceling",
            ],
        );
        assert!(
            output.status.success(),
            "A3959 ANC writes failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let values: Value = serde_json::from_slice(&output.stdout).expect("--json is valid JSON");
        assert_eq!(values[0]["settingId"], "noiseCancelingMode");
        assert_eq!(
            values[0]["value"],
            serde_json::json!({"type": "string", "value": "Adaptive"}),
            "the confirmed read-back reports the requested automation mode"
        );
        assert_eq!(values[1]["settingId"], "multiSceneNoiseCanceling");
        assert_eq!(
            values[1]["value"],
            serde_json::json!({"type": "string", "value": "Indoor"}),
            "the confirmed read-back reports the requested scenario"
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("noiseCancelingMode: applied (String(\"Adaptive\"))"),
            "{stderr}"
        );
        assert!(
            stderr.contains("multiSceneNoiseCanceling: applied (String(\"Indoor\"))"),
            "{stderr}"
        );

        // The adaptive strength is information only: the write is refused
        // before any frame and the process exits 1.
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "adaptiveNoiseCanceling=3",
            ],
        );
        assert_eq!(output.status.code(), Some(1));
        assert!(
            String::from_utf8_lossy(&output.stderr)
                .contains("can't set value of read only information setting"),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            !String::from_utf8_lossy(&output.stdout).contains("applied"),
            "the read-only value must be refused before transmission"
        );
    }

    #[test]
    fn a3959_anc_subfields_are_written_and_read_back() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3959);

        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "manualNoiseCanceling=3",
                "--get",
                "manualNoiseCanceling",
                "--set",
                "adaptiveNoiseCancelingSensitivityLevel=7",
                "--get",
                "adaptiveNoiseCancelingSensitivityLevel",
                "--set",
                "windNoiseSuppression=false",
                "--get",
                "windNoiseSuppression",
            ],
        );
        assert!(
            output.status.success(),
            "A3959 ANC writes failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains("manualNoiseCanceling: applied (I32(3))"),
            "{stdout}"
        );
        assert!(
            stdout.contains("adaptiveNoiseCancelingSensitivityLevel: applied (I32(7))"),
            "{stdout}"
        );
        assert!(
            stdout.contains("windNoiseSuppression: applied (Bool(false))"),
            "{stdout}"
        );

        // Both ranges are the legacy ones: the level is 1..=5 and the
        // sensitivity 0..=10.
        for (assignment, expected) in [
            ("manualNoiseCanceling=6", "out of the expected range"),
            (
                "adaptiveNoiseCancelingSensitivityLevel=11",
                "out of the expected range",
            ),
        ] {
            let output = run(
                dir.path(),
                &[
                    "device",
                    "--mac-address",
                    &mac,
                    "setting",
                    "--set",
                    assignment,
                ],
            );
            assert_eq!(output.status.code(), Some(1), "{assignment}");
            assert!(
                String::from_utf8_lossy(&output.stderr).contains(expected),
                "{assignment}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(
                !String::from_utf8_lossy(&output.stdout).contains("applied"),
                "{assignment} must be refused before transmission"
            );
        }
    }

    #[test]
    fn a3909_acknowledges_the_custom_curve_without_echoing_the_old_bands() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3909);

        // The custom gains are not part of the A3909 state, so the matching
        // acknowledgement is the only evidence and no value is echoed.
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "volumeAdjustments=6,3,0,-3,-6,1,-1,-2",
            ],
        );
        assert!(
            output.status.success(),
            "custom curve failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains("volumeAdjustments: accepted (acknowledged)"),
            "{stdout}"
        );
        assert!(!stdout.contains("applied"), "{stdout}");
        assert!(!stdout.contains("I16Vec"), "{stdout}");

        // A factory preset write is confirmed by a fresh state read.
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "presetEqualizerProfile=Rock",
            ],
        );
        assert!(output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stdout)
                .contains("presetEqualizerProfile: applied (OptionalString(Some(\"Rock\")))"),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
    }

    #[test]
    fn a3951_restores_the_legacy_button_command() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3951);

        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--get",
                "leftSinglePress",
            ],
        );
        assert!(output.status.success());
        assert!(String::from_utf8_lossy(&output.stdout).contains("VolumeUp"));

        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "leftSinglePress=PlayPause",
                "--get",
                "leftSinglePress",
            ],
        );
        assert!(
            output.status.success(),
            "button write failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains("leftSinglePress: applied (OptionalString(Some(\"PlayPause\")))"),
            "{stdout}"
        );
        assert!(stdout.contains("PlayPause"), "{stdout}");

        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "leftSinglePress=VolumeUp",
            ],
        );
        assert!(output.status.success());
    }

    #[test]
    fn d1301_alarm_and_timer_commands_are_confirmed() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), D1301);

        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--get",
                "autoStopTimer",
                "--get",
                "autoStopTimerDuration",
            ],
        );
        assert!(
            output.status.success(),
            "timer read failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );

        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "autoStopTimer=true",
                "--set",
                "autoStopTimerDuration=30",
                "--get",
                "autoStopTimer",
                "--get",
                "autoStopTimerDuration",
            ],
        );
        assert!(
            output.status.success(),
            "timer write failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains("autoStopTimer: applied (Bool(true))"),
            "{stdout}"
        );
        assert!(
            stdout.contains("autoStopTimerDuration: applied (I32(30))"),
            "{stdout}"
        );
        assert!(stdout.contains("true"), "{stdout}");
        assert!(stdout.contains("30"), "{stdout}");

        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "createAlarm=",
                "--set",
                "alarm1Time=07:30",
                "--get",
                "alarm1Time",
            ],
        );
        assert!(
            output.status.success(),
            "alarm write failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains("createAlarm: applied (Bool(true))"),
            "{stdout}"
        );
        assert!(
            stdout.contains("alarm1Time: applied (I32(450))"),
            "{stdout}"
        );
        assert!(stdout.contains("07:30"), "{stdout}");
    }

    #[test]
    fn saved_equalizer_profiles_keep_the_legacy_import_export_contract() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3954);

        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "customEqualizerProfile=+Bass",
                "--get",
                "customEqualizerProfile",
            ],
        );
        assert!(
            output.status.success(),
            "saving a profile failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            String::from_utf8_lossy(&output.stdout).contains("Bass"),
            "the saved profile is listed"
        );

        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "exportCustomEqualizerProfiles=Bass",
                "--get",
                "exportCustomEqualizerProfilesOutput",
            ],
        );
        assert!(output.status.success());
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("\"name\":\"Bass\""), "{stdout}");
        assert!(stdout.contains("volumeAdjustments"), "{stdout}");

        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "customEqualizerProfile=Bass",
            ],
        );
        assert!(
            output.status.success(),
            "applying a saved profile failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            String::from_utf8_lossy(&output.stdout)
                .contains("customEqualizerProfile: applied (OptionalString(Some(\"Bass\")))"),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );

        let imported = r#"[{"name":"Imported","volumeAdjustments":[1,2,3,4,5,6,7,8]}]"#;
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                &format!("importCustomEqualizerProfiles={imported}"),
                "--get",
                "customEqualizerProfile",
            ],
        );
        assert!(
            output.status.success(),
            "importing profiles failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            String::from_utf8_lossy(&output.stdout).contains("Bass"),
            "the imported profile joins the saved list without changing the applied curve"
        );
    }

    #[test]
    fn an_unavailable_setting_refusal_stops_the_following_write() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3954);

        // The legacy command layer stopped at an unavailable setting; a later
        // write must not be transmitted after the refusal.
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "serialNumber=0123456789ABCDEF",
                "--set",
                "wearingDetection=true",
            ],
        );
        assert_eq!(output.status.code(), Some(1));
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stdout.contains("unsupported setting for A3954"), "{stdout}");
        assert!(
            !stdout.contains("wearingDetection: applied"),
            "no later write may be applied after the refusal: {stdout}"
        );
        assert!(!stdout.contains("OK"), "{stdout}");
        assert!(stderr.contains("unsupported setting for A3954"), "{stderr}");
        assert!(!stderr.contains("unconfirmed"), "{stderr}");
    }

    #[test]
    fn a_corrupt_saved_profile_row_does_not_break_ordinary_commands() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3954);
        insert_profile_row(dir.path(), A3954, "Corrupt", "\"not-a-curve\"");

        // The ordinary command reads only the confirmed device state; it must
        // not open the saved profile storage at all.
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--get",
                "ambientSoundMode",
            ],
        );
        assert!(
            output.status.success(),
            "a corrupt profile row must not break an unrelated command: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            String::from_utf8_lossy(&output.stdout).contains("NoiseCanceling"),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );

        // An ordinary write does not need the saved profiles either.
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "wearingDetection=true",
            ],
        );
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );

        // A command that needs the saved profiles reports the typed load error
        // with the command's failure exit code; the session is still released.
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--get",
                "customEqualizerProfile",
            ],
        );
        assert_eq!(output.status.code(), Some(1));
        assert!(
            String::from_utf8_lossy(&output.stderr)
                .contains("failed to read the saved equalizer profiles"),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn old_saved_profile_band_counts_are_normalized_when_applied() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3954);
        // Old installations stored six- and ten-band curves. The legacy handler
        // padded a short curve with zeros and truncated a longer one to the
        // visible bands of the model.
        insert_legacy_profile(dir.path(), A3954, "SixBand", &[10, 20, 30, 40, 50, 60]);
        insert_legacy_profile(
            dir.path(),
            A3954,
            "TenBand",
            &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
        );

        for (name, applied_curve) in [
            ("SixBand", "[10, 20, 30, 40, 50, 60, 0, 0]"),
            ("TenBand", "[1, 2, 3, 4, 5, 6, 7, 8]"),
        ] {
            let output = run(
                dir.path(),
                &[
                    "device",
                    "--mac-address",
                    &mac,
                    "setting",
                    "--set",
                    &format!("customEqualizerProfile={name}"),
                    "--get",
                    "volumeAdjustments",
                    "--get",
                    "customEqualizerProfile",
                ],
            );
            assert!(
                output.status.success(),
                "{name} failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(
                stdout.contains(&format!(
                    "customEqualizerProfile: applied (OptionalString(Some(\"{name}\")))"
                )),
                "{name}: {stdout}"
            );
            assert!(stdout.contains(applied_curve), "{name}: {stdout}");
            // The normalized curve is also matched back to its saved name.
            assert!(stdout.contains(name), "{name}: {stdout}");
        }

        // Restore the reference curve of the virtual Liberty 4 Pro.
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "volumeAdjustments=18,8,0,0,0,0,0,0",
            ],
        );
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn a3035_double_press_uses_the_legacy_optional_action() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3035);

        let settings = list_settings(dir.path(), &mac, &[]);
        assert_eq!(settings["doublePress"]["type"], "optionalSelect");
        assert_eq!(
            settings["doublePress"]["setting"]["options"],
            serde_json::json!(["BassUp"])
        );

        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "doublePress=",
                "--get",
                "doublePress",
                "--set",
                "doublePress=BassUp",
            ],
        );
        assert!(
            output.status.success(),
            "double press failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains("doublePress: applied (OptionalString(None))"),
            "{stdout}"
        );
        assert!(
            stdout.contains("doublePress: applied (OptionalString(Some(\"BassUp\")))"),
            "{stdout}"
        );
        assert!(stdout.contains("BassUp"), "{stdout}");
    }

    #[test]
    fn a3330_call_buttons_use_the_legacy_action_table() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3330);

        let settings = list_settings(dir.path(), &mac, &[]);
        assert_eq!(
            settings["leftDoublePressDuringCall"]["type"],
            "optionalSelect"
        );
        assert_eq!(
            settings["leftDoublePressDuringCall"]["setting"]["options"],
            serde_json::json!(["DeclineCall", "AnswerCall"])
        );

        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "leftDoublePressDuringCall=DeclineCall",
                "--get",
                "leftDoublePressDuringCall",
            ],
        );
        assert!(
            output.status.success(),
            "call button failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains(
                "leftDoublePressDuringCall: applied (OptionalString(Some(\"DeclineCall\")))"
            ),
            "{stdout}"
        );
        assert!(stdout.contains("DeclineCall"), "{stdout}");

        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "leftDoublePressDuringCall=AnswerCall",
            ],
        );
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    /// The disable-all-buttons operation is the inverted `buttonsEnabled` flag of the button category. The catalog
    /// lists it only when the model reports the flag, and a write is confirmed by the fresh state read.
    #[test]
    fn the_disable_all_buttons_flag_is_listed_and_written() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3330);

        let settings = list_settings(dir.path(), &mac, &[]);
        assert_eq!(
            settings["buttonsEnabled"]["type"], "toggle",
            "the inverted enabled flag is a toggle, like every other flag of the category"
        );
        let before = get_setting_json(dir.path(), &mac, "buttonsEnabled");
        assert_eq!(before["type"], "bool");
        let before_value = before["value"].as_bool().expect("the flag is a boolean");
        let requested = if before_value {
            "buttonsEnabled=false"
        } else {
            "buttonsEnabled=true"
        };
        // One invocation writes and reads: every invocation opens a fresh virtual connection, so a second invocation
        // would read the reference state again instead of the confirmed write of this one.
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--json",
                "--set",
                requested,
                "--get",
                "buttonsEnabled",
            ],
        );
        assert!(
            output.status.success(),
            "the disable-all-buttons write failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let values: Value = serde_json::from_slice(&output.stdout).expect("the get result is JSON");
        assert_eq!(
            values[0]["value"]["value"].as_bool(),
            Some(!before_value),
            "the fresh read-back reports the written flag: {values}"
        );
    }

    #[test]
    fn a3876_colorful_lights_are_confirmed_by_read_back() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3876);

        let settings = list_settings(dir.path(), &mac, &[]);
        assert_eq!(settings["lightsEnabled"]["type"], "toggle");
        assert_eq!(
            settings["lightsBrightness"]["setting"],
            serde_json::json!({"start": 1, "end": 10, "step": 1})
        );
        assert_eq!(
            settings["autoLightsOffMinutes"]["setting"],
            serde_json::json!({"start": 1, "end": 120, "step": 1})
        );
        assert_eq!(
            settings["lightsMode"]["setting"]["options"],
            serde_json::json!(["LightOn", "Breathing", "Flash", "MusicFollows"])
        );
        assert_eq!(settings["lightsColor"]["type"], "hueColorPicker");

        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "lightsEnabled=false",
                "--set",
                "lightsBrightness=7",
                "--set",
                "autoLightsOffMinutes=30",
                "--set",
                "lightsMode=Flash",
                "--get",
                "lightsMode",
            ],
        );
        assert!(
            output.status.success(),
            "colorful lights failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains("lightsEnabled: applied (Bool(false))"),
            "{stdout}"
        );
        assert!(
            stdout.contains("lightsBrightness: applied (I32(7))"),
            "{stdout}"
        );
        assert!(
            stdout.contains("autoLightsOffMinutes: applied (I32(30))"),
            "{stdout}"
        );
        assert!(
            stdout.contains("lightsMode: applied (String(\"Flash\"))"),
            "{stdout}"
        );
        assert!(stdout.contains("Flash"), "{stdout}");

        // The hue picker writes the RGB color the legacy handler rendered; the
        // fresh state reports the same hue back.
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--json",
                "--set",
                "lightsColor=120",
                "--get",
                "lightsColor",
            ],
        );
        assert!(
            output.status.success(),
            "color write failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let values: Value = serde_json::from_slice(&output.stdout).expect("stdout is JSON");
        assert_eq!(values[0]["settingId"], "lightsColor");
        assert_eq!(values[0]["value"]["type"], "f32");
        assert_eq!(
            values[0]["value"]["value"].as_f64(),
            Some(120.0),
            "the green hue round-trips through the reported RGB color"
        );

        // Restore the reference values of the A3876 state.
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "lightsEnabled=true",
                "--set",
                "lightsBrightness=4",
                "--set",
                "autoLightsOffMinutes=45",
                "--set",
                "lightsMode=Breathing",
                "--set",
                "lightsColor=194.44444",
            ],
        );
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn dual_battery_buttons_use_the_confirmed_tws_state() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3936);

        let settings = list_settings(dir.path(), &mac, &[]);
        assert_eq!(settings["leftDoublePress"]["type"], "optionalSelect");
        assert!(
            settings["leftDoublePress"]["setting"]["options"]
                .as_array()
                .is_some_and(|options| options.iter().any(|option| option == "NextSong")),
            "{}",
            settings["leftDoublePress"]
        );

        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--get",
                "leftDoublePress",
                "--set",
                "leftDoublePress=VolumeUp",
                "--get",
                "leftDoublePress",
                "--set",
                "leftDoublePress=NextSong",
            ],
        );
        assert!(
            output.status.success(),
            "dual button failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains("leftDoublePress: applied (OptionalString(Some(\"VolumeUp\")))"),
            "{stdout}"
        );
        assert!(stdout.contains("NextSong"), "{stdout}");

        // A disabled button is enabled through the legacy two-frame sequence
        // and disabled again with the same optional select.
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "leftSinglePress=PlayPause",
                "--get",
                "leftSinglePress",
                "--set",
                "leftSinglePress=",
            ],
        );
        assert!(
            output.status.success(),
            "single button failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains("leftSinglePress: applied (OptionalString(Some(\"PlayPause\")))"),
            "{stdout}"
        );
        assert!(
            stdout.contains("leftSinglePress: applied (OptionalString(None))"),
            "{stdout}"
        );
    }

    #[test]
    fn a3954_manual_mode_strengths_are_listed_read_and_written() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3954);

        // The confirmed mode is noise canceling at slider position 11, so only
        // the noise-canceling strength is listed.
        let settings = list_settings(dir.path(), &mac, &[]);
        let ids = setting_ids(&settings);
        assert!(
            ids.contains(&"manualNoiseCanceling"),
            "the noise-canceling strength should be listed"
        );
        assert!(
            !ids.contains(&"manualTransparency"),
            "the transparency strength is listed only in transparency mode"
        );
        assert_eq!(settings["manualNoiseCanceling"]["type"], "i32Range");
        assert_eq!(
            settings["manualNoiseCanceling"]["setting"],
            serde_json::json!({"start": 1, "end": 5, "step": 1}),
            "the legacy one-to-five range"
        );
        assert_eq!(
            get_setting_json(dir.path(), &mac, "manualNoiseCanceling"),
            serde_json::json!({"type": "i32", "value": 5}),
            "the confirmed position 11 is the legacy strength 5"
        );

        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--json",
                "--set",
                "manualNoiseCanceling=2",
                "--get",
                "manualNoiseCanceling",
                "--set",
                "ambientSoundMode=Transparency",
                "--set",
                "manualTransparency=4",
                "--get",
                "manualTransparency",
                "--set",
                "ambientSoundMode=Normal",
            ],
        );
        assert!(
            output.status.success(),
            "the manual strengths failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let values: Value = serde_json::from_slice(&output.stdout).expect("--json is valid JSON");
        assert_eq!(values[0]["settingId"], "manualNoiseCanceling");
        assert_eq!(
            values[0]["value"],
            serde_json::json!({"type": "i32", "value": 2}),
            "the fresh read-back reports the requested strength"
        );
        assert_eq!(values[1]["settingId"], "manualTransparency");
        assert_eq!(
            values[1]["value"],
            serde_json::json!({"type": "i32", "value": 4}),
            "the transparency strength keeps its mirrored mapping"
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("manualNoiseCanceling: applied (I32(2))"),
            "{stderr}"
        );
        assert!(
            stderr.contains("manualTransparency: applied (I32(4))"),
            "{stderr}"
        );

        // A strength of the mode the device is not in is refused as unavailable.
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "ambientSoundMode=Normal",
                "--get",
                "manualNoiseCanceling",
            ],
        );
        assert!(!output.status.success());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("does not use setting id manualNoiseCanceling"),
            "{stderr}"
        );
    }

    #[test]
    fn d1301_auto_power_off_prompt_is_read_written_and_confirmed() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), D1301);

        let settings = list_settings(dir.path(), &mac, &[]);
        for expected in [
            "autoPowerOffPrompt",
            "listeningModePrompt",
            "noiseCancelingPrompt",
            "incomingCallsDuringBluetoothMode",
        ] {
            assert!(
                setting_ids(&settings).contains(&expected),
                "{expected} should be listed"
            );
            assert_eq!(settings[expected]["type"], "toggle");
        }
        assert_eq!(
            get_setting_json(dir.path(), &mac, "autoPowerOffPrompt"),
            serde_json::json!({"type": "bool", "value": false})
        );

        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--json",
                "--set",
                "autoPowerOffPrompt=true",
                "--get",
                "autoPowerOffPrompt",
                "--set",
                "listeningModePrompt=false",
                "--get",
                "listeningModePrompt",
            ],
        );
        assert!(
            output.status.success(),
            "the D1301 prompt writes failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let values: Value = serde_json::from_slice(&output.stdout).expect("--json is valid JSON");
        assert_eq!(values[0]["settingId"], "autoPowerOffPrompt");
        assert_eq!(
            values[0]["value"],
            serde_json::json!({"type": "bool", "value": true}),
            "the fresh read-back confirms the auto-power-off prompt"
        );
        assert_eq!(values[1]["settingId"], "listeningModePrompt");
        assert_eq!(
            values[1]["value"],
            serde_json::json!({"type": "bool", "value": false})
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("autoPowerOffPrompt: applied (Bool(true))"),
            "{stderr}"
        );
    }

    #[test]
    fn a3955_adaptive_noise_canceling_is_read_only_information() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3955);

        let settings = list_settings(dir.path(), &mac, &[]);
        assert!(
            setting_ids(&settings).contains(&"adaptiveNoiseCanceling"),
            "the P40i reports its adaptive level"
        );
        assert_eq!(settings["adaptiveNoiseCanceling"]["type"], "information");
        assert_eq!(
            get_setting_json(dir.path(), &mac, "adaptiveNoiseCanceling"),
            serde_json::json!({"type": "string", "value": "Weak"}),
            "the legacy adaptive-level value string"
        );

        // The information entry has no write: the request is refused before any
        // frame and the process exits 1. The executor regression asserts the
        // transport recorded no frame for the refusal.
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "adaptiveNoiseCanceling=3",
            ],
        );
        assert!(!output.status.success());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("read only"), "{stderr}");
    }

    /// The parity matrix's exceptions are explicit in the catalog: a request for one is refused as a typed
    /// unsupported setting (write) or an unused setting id (read), never silently accepted.
    #[test]
    fn the_parity_matrix_exceptions_are_explicit_unsupported_settings() {
        let dir = tempdir().expect("temporary directory");

        // A3955 immersiveExperience: written with an acknowledgement and with no readable state field, so the
        // catalog has no value to show and the window never presents the acknowledged choice as a confirmed one.
        let mac = add_demo(dir.path(), A3955);
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "immersiveExperience=MovieMode",
            ],
        );
        assert_eq!(output.status.code(), Some(1));
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains("unsupported setting for A3955"),
            "the acknowledgement-only experience is refused as unsupported: {stdout}"
        );
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--get",
                "immersiveExperience",
            ],
        );
        assert_eq!(output.status.code(), Some(1));
        assert!(
            String::from_utf8_lossy(&output.stderr)
                .contains("does not use setting id immersiveExperience"),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );

        // A3031/A3951 side tone: the drivers parse and publish it read-only, but the legacy registration has no
        // setting id or write body, so the catalog exposes neither and both are typed refusals.
        for (model, name) in [(A3031, "A3031"), (A3951, "A3951")] {
            let mac = add_demo(dir.path(), model);
            let output = run(
                dir.path(),
                &[
                    "device",
                    "--mac-address",
                    &mac,
                    "setting",
                    "--get",
                    "sideTone",
                ],
            );
            assert_eq!(output.status.code(), Some(1));
            assert!(
                String::from_utf8_lossy(&output.stderr)
                    .contains(&format!("{name} does not use setting id sideTone")),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let output = run(
                dir.path(),
                &[
                    "device",
                    "--mac-address",
                    &mac,
                    "setting",
                    "--set",
                    "sideTone=true",
                ],
            );
            assert_eq!(output.status.code(), Some(1));
            assert!(
                String::from_utf8_lossy(&output.stdout)
                    .contains(&format!("unsupported setting for {name}")),
                "the read-only side tone has no write body: {}",
                String::from_utf8_lossy(&output.stdout)
            );
        }
    }

    /// One batch-2 single-battery family: its code, confirmed catalog ids, battery, firmware and charging flag.
    type SingleStateFamily = (
        &'static str,
        &'static [&'static str],
        &'static str,
        &'static str,
        Option<&'static str>,
    );

    /// The confirmed catalog and information rows of the eight single-battery families the batch-2 parity fill
    /// covers: the Q20i, Q11i, Life 2 Neo, the Life Q35 family and the Motion+ speaker. Each model's virtual
    /// responder reports its own reference state, so the catalog is the model's own, not a copy.
    const SINGLE_STATE_FAMILIES: &[SingleStateFamily] = &[
        (
            A3004,
            &[
                "ambientSoundMode",
                "customEqualizerProfile",
                "presetEqualizerProfile",
                "volumeAdjustments",
                "importCustomEqualizerProfiles",
                "exportCustomEqualizerProfiles",
                "exportCustomEqualizerProfilesOutput",
                "firmwareVersion",
                "batteryLevel",
                "isCharging",
            ],
            "80%",
            "00.26",
            Some("NotCharging"),
        ),
        (
            A3005,
            &[
                "customEqualizerProfile",
                "presetEqualizerProfile",
                "volumeAdjustments",
                "importCustomEqualizerProfiles",
                "exportCustomEqualizerProfiles",
                "exportCustomEqualizerProfilesOutput",
                "dualConnections",
                "autoPowerOff",
                "firmwareVersion",
                "batteryLevel",
                "isCharging",
            ],
            "80%",
            "01.21",
            Some("NotCharging"),
        ),
        (
            A3033,
            &[
                "customEqualizerProfile",
                "presetEqualizerProfile",
                "volumeAdjustments",
                "importCustomEqualizerProfiles",
                "exportCustomEqualizerProfiles",
                "exportCustomEqualizerProfilesOutput",
                "wearingDetection",
                "firmwareVersion",
                "batteryLevel",
                "isCharging",
            ],
            "80%",
            "01.21",
            Some("NotCharging"),
        ),
        (
            A3027,
            &[
                "ambientSoundMode",
                "noiseCancelingMode",
                "customEqualizerProfile",
                "presetEqualizerProfile",
                "volumeAdjustments",
                "importCustomEqualizerProfiles",
                "exportCustomEqualizerProfiles",
                "exportCustomEqualizerProfilesOutput",
                "wearingDetection",
                "firmwareVersion",
                "batteryLevel",
                "isCharging",
            ],
            "100%",
            "01.20",
            Some("NotCharging"),
        ),
        (
            A3028,
            &[
                "ambientSoundMode",
                "noiseCancelingMode",
                "customEqualizerProfile",
                "presetEqualizerProfile",
                "volumeAdjustments",
                "importCustomEqualizerProfiles",
                "exportCustomEqualizerProfiles",
                "exportCustomEqualizerProfilesOutput",
                "firmwareVersion",
                "batteryLevel",
                "isCharging",
            ],
            "100%",
            "02.30",
            Some("NotCharging"),
        ),
        (
            A3029,
            &[
                "ambientSoundMode",
                "noiseCancelingMode",
                "customEqualizerProfile",
                "presetEqualizerProfile",
                "volumeAdjustments",
                "importCustomEqualizerProfiles",
                "exportCustomEqualizerProfiles",
                "exportCustomEqualizerProfilesOutput",
                "firmwareVersion",
                "batteryLevel",
                "isCharging",
            ],
            "100%",
            "02.30",
            Some("NotCharging"),
        ),
        (
            A3030,
            &[
                "ambientSoundMode",
                "noiseCancelingMode",
                "customEqualizerProfile",
                "presetEqualizerProfile",
                "volumeAdjustments",
                "importCustomEqualizerProfiles",
                "exportCustomEqualizerProfiles",
                "exportCustomEqualizerProfilesOutput",
                "wearingDetection",
                "firmwareVersion",
                "batteryLevel",
                "isCharging",
            ],
            "100%",
            "01.20",
            Some("NotCharging"),
        ),
        (
            A3116,
            &[
                "powerOff",
                "presetEqualizerProfile",
                "customEqualizerProfile",
                "volumeAdjustments",
                "importCustomEqualizerProfiles",
                "exportCustomEqualizerProfiles",
                "exportCustomEqualizerProfilesOutput",
                "voicePrompt",
                "volume",
                "autoPowerOff",
                "firmwareVersion",
                "batteryLevel",
                "isCharging",
            ],
            "100%",
            "38.39",
            Some("NotCharging"),
        ),
    ];

    /// The single-battery families list their own confirmed catalog and report their confirmed information rows
    /// through the device commands, so every information capability the parity matrix lists for them is readable.
    #[test]
    fn the_single_state_families_list_and_read_their_confirmed_information() {
        let dir = tempdir().expect("temporary directory");
        for &(model, expected_ids, battery, firmware, charging) in SINGLE_STATE_FAMILIES {
            let mac = add_demo(dir.path(), model);

            let settings = list_settings(dir.path(), &mac, &[]);
            let mut ids = setting_ids(&settings);
            ids.sort_unstable();
            let mut wanted = expected_ids.to_vec();
            wanted.sort_unstable();
            assert_eq!(
                wanted, ids,
                "{model} lists the settings its confirmed state reports"
            );

            assert_eq!(
                get_setting_json(dir.path(), &mac, "batteryLevel"),
                serde_json::json!({"type": "string", "value": battery}),
                "{model} reports its confirmed battery"
            );
            assert_eq!(
                get_setting_json(dir.path(), &mac, "firmwareVersion"),
                serde_json::json!({"type": "string", "value": firmware}),
                "{model} reports its confirmed firmware"
            );
            if let Some(charging) = charging {
                assert_eq!(
                    get_setting_json(dir.path(), &mac, "isCharging"),
                    serde_json::json!({"type": "string", "value": charging}),
                    "{model} reports its confirmed charging flag"
                );
            }
        }
    }

    /// The value a fresh read reports for one `--set` write, from the value the write itself carries: the command
    /// line confirms every write by reading the same setting back.
    fn reported_after(write: &str) -> (&str, serde_json::Value) {
        let (id, value) = write.split_once('=').expect("a setting write");
        // A button gesture is an optional action selection rather than a plain string.
        if id.contains("Press") {
            return (
                id,
                serde_json::json!({"type": "optionalString", "value": value}),
            );
        }
        let reported = if let Ok(boolean) = value.parse::<bool>() {
            serde_json::json!({"type": "bool", "value": boolean})
        } else if let Ok(number) = value.parse::<i64>() {
            serde_json::json!({"type": "i32", "value": number})
        } else {
            serde_json::json!({"type": "string", "value": value})
        };
        (id, reported)
    }

    /// The single-battery families write and confirm their modes and settings: each model's own mode table and
    /// toggles, the Q11i's auto power off, and the Motion+'s volume and acknowledged power-off action.
    #[test]
    fn the_single_state_families_write_and_confirm_their_controls() {
        let dir = tempdir().expect("temporary directory");

        // The writes each model admits, and the reads the command line confirms them with. The acknowledged
        // power-off action is checked apart because it carries no value to read back.
        let cycles: &[(&str, &[&str])] = &[
            (A3004, &["ambientSoundMode=Transparency"]),
            (A3005, &["autoPowerOff=30m"]),
            (A3033, &["wearingDetection=false"]),
            (
                A3027,
                &[
                    "ambientSoundMode=Transparency",
                    "noiseCancelingMode=Indoor",
                    "wearingDetection=false",
                ],
            ),
            (
                A3028,
                &["ambientSoundMode=Transparency", "noiseCancelingMode=Indoor"],
            ),
            (
                A3029,
                &["ambientSoundMode=Transparency", "noiseCancelingMode=Indoor"],
            ),
            (
                A3030,
                &[
                    "ambientSoundMode=Transparency",
                    "noiseCancelingMode=Indoor",
                    "wearingDetection=false",
                ],
            ),
            (A3116, &["volume=5", "autoPowerOff=ThirtyMintes"]),
        ];
        for &(model, writes) in cycles {
            let mac = add_demo(dir.path(), model);
            let expected: Vec<(&str, serde_json::Value)> =
                writes.iter().map(|write| reported_after(write)).collect();
            let reads: Vec<&str> = expected.iter().map(|(id, _)| *id).collect();
            let values = write_and_read_back(dir.path(), &mac, writes, &reads);
            assert_reported(&values, &expected);
        }

        // A capability can be read-only on this surface and still be available: the Q11i publishes the confirmed
        // dual-connections state the Connections page and the device commands read.
        let mac = add_demo(dir.path(), A3005);
        assert_eq!(
            get_setting_json(dir.path(), &mac, "dualConnections"),
            serde_json::json!({"type": "bool", "value": true}),
            "the Q11i reports its confirmed dual connections"
        );

        // The Motion+ acknowledges the power-off action instead of publishing a value.
        let mac = add_demo(dir.path(), A3116);
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "powerOff=true",
            ],
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "the power off failed: {stdout}");
        assert!(
            stdout.contains("powerOff: accepted (acknowledged)"),
            "the Motion+ acknowledges the power off: {stdout}"
        );
    }

    /// Every single-battery family keeps the user's own equalizer curve and named custom profile: the confirmed
    /// band values of the model's own scale are written, a profile is saved from them and read back by name.
    #[test]
    fn the_single_state_families_keep_their_custom_equalizer_profiles() {
        let dir = tempdir().expect("temporary directory");
        let curves: &[(&str, &str)] = &[
            (A3004, "10,-20,30,-40,50,-60,70,-80"),
            (A3005, "10,-20,30,-40,50,-60,70,-80"),
            (A3033, "10,-20,30,-40,50,-60,70,-80"),
            (A3027, "10,-20,30,-40,50,-60,70,-80"),
            (A3028, "10,-20,30,-40,50,-60,70,-80"),
            (A3029, "10,-20,30,-40,50,-60,70,-80"),
            (A3030, "10,-20,30,-40,50,-60,70,-80"),
            (A3116, "3,-3,2,-2,1,-1,0,2,-2"),
        ];
        for &(model, curve) in curves {
            let mac = add_demo(dir.path(), model);
            let write_curve = format!("volumeAdjustments={curve}");
            let output = run(
                dir.path(),
                &[
                    "device",
                    "--mac-address",
                    &mac,
                    "setting",
                    "--json",
                    "--set",
                    &write_curve,
                    "--set",
                    "customEqualizerProfile=+Parity",
                    "--get",
                    "customEqualizerProfile",
                    "--get",
                    "volumeAdjustments",
                ],
            );
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                output.status.success(),
                "{model} equalizer failed: {stderr}"
            );
            assert!(
                stderr.contains("volumeAdjustments: applied ("),
                "{model} confirms the curve: {stderr}"
            );
            assert!(
                stderr.contains("customEqualizerProfile: applied ("),
                "{model} confirms the custom profile: {stderr}"
            );
            let values: serde_json::Value =
                serde_json::from_slice(&output.stdout).expect("the reads are JSON");
            assert_eq!(values[0]["settingId"], "customEqualizerProfile", "{model}");
            assert_eq!(
                values[0]["value"],
                serde_json::json!({"type": "optionalString", "value": "Parity"}),
                "{model} reads its saved custom profile back by name"
            );
            assert_eq!(values[1]["settingId"], "volumeAdjustments", "{model}");
            let gains: Vec<i64> = curve
                .split(',')
                .map(|gain| gain.parse().expect("a band gain"))
                .collect();
            assert_eq!(
                values[1]["value"],
                serde_json::json!({"type": "i16Vec", "value": gains}),
                "{model} reads its confirmed curve back"
            );
        }
    }

    /// The separate-identity families list the exact catalog their confirmed state reports and read every
    /// information row it carries: both per-earbud batteries and firmware versions, the TWS status, and the
    /// Vortex's host device. A row the state does not report (a charging flag, the Liberty 2 Pro's absent left
    /// battery, the Liberty family's host device) stays out of the catalog instead of being invented.
    #[test]
    fn the_separate_identity_families_list_and_read_their_confirmed_information() {
        struct Case {
            model: &'static str,
            ids: &'static [&'static str],
            rows: &'static [(&'static str, &'static str)],
        }
        let cases = [
            Case {
                model: A3031,
                ids: &[
                    "ambientSoundMode",
                    "autoPowerOff",
                    "batteryLevelLeft",
                    "batteryLevelRight",
                    "customEqualizerProfile",
                    "presetEqualizerProfile",
                    "exportCustomEqualizerProfiles",
                    "exportCustomEqualizerProfilesOutput",
                    "firmwareVersionLeft",
                    "firmwareVersionRight",
                    "hostDevice",
                    "importCustomEqualizerProfiles",
                    "noiseCancelingMode",
                    "touchTone",
                    "twsStatus",
                    "volumeAdjustments",
                    "isChargingLeft",
                    "isChargingRight",
                ],
                rows: &[
                    ("batteryLevelLeft", "100%"),
                    ("batteryLevelRight", "80%"),
                    ("firmwareVersionLeft", "01.10"),
                    ("firmwareVersionRight", "01.20"),
                    ("twsStatus", "Connected"),
                    ("hostDevice", "Left"),
                ],
            },
            Case {
                model: A3909,
                ids: &[
                    "batteryLevelRight",
                    "customEqualizerProfile",
                    "exportCustomEqualizerProfiles",
                    "exportCustomEqualizerProfilesOutput",
                    "firmwareVersionLeft",
                    "firmwareVersionRight",
                    "importCustomEqualizerProfiles",
                    "leftDoublePress",
                    "leftLongPress",
                    "presetEqualizerProfile",
                    "rightDoublePress",
                    "rightLongPress",
                    "twsStatus",
                    "volumeAdjustments",
                    "isChargingLeft",
                    "isChargingRight",
                ],
                rows: &[
                    ("batteryLevelRight", "100%"),
                    ("firmwareVersionLeft", "01.28"),
                    ("firmwareVersionRight", "01.28"),
                    ("twsStatus", "Disconnected"),
                ],
            },
            Case {
                model: A3926,
                ids: &[
                    "batteryLevelLeft",
                    "batteryLevelRight",
                    "customEqualizerProfile",
                    "presetEqualizerProfile",
                    "exportCustomEqualizerProfiles",
                    "exportCustomEqualizerProfilesOutput",
                    "firmwareVersionLeft",
                    "firmwareVersionRight",
                    "importCustomEqualizerProfiles",
                    "leftDoublePress",
                    "leftLongPress",
                    "leftSinglePress",
                    "resetButtonsToDefault",
                    "rightDoublePress",
                    "rightLongPress",
                    "rightSinglePress",
                    "twsStatus",
                    "volumeAdjustments",
                    "hostDevice",
                    "isChargingLeft",
                    "isChargingRight",
                ],
                rows: &[
                    ("batteryLevelLeft", "60%"),
                    ("batteryLevelRight", "80%"),
                    ("firmwareVersionLeft", "01.60"),
                    ("firmwareVersionRight", "01.60"),
                    ("twsStatus", "Connected"),
                ],
            },
            Case {
                model: A3930,
                ids: &[
                    "ambientSoundMode",
                    "batteryLevelLeft",
                    "batteryLevelRight",
                    "customEqualizerProfile",
                    "presetEqualizerProfile",
                    "exportCustomEqualizerProfiles",
                    "exportCustomEqualizerProfilesOutput",
                    "firmwareVersionLeft",
                    "firmwareVersionRight",
                    "importCustomEqualizerProfiles",
                    "leftDoublePress",
                    "leftLongPress",
                    "leftSinglePress",
                    "resetButtonsToDefault",
                    "rightDoublePress",
                    "rightLongPress",
                    "rightSinglePress",
                    "twsStatus",
                    "volumeAdjustments",
                    "hostDevice",
                    "isChargingLeft",
                    "isChargingRight",
                ],
                rows: &[
                    ("batteryLevelLeft", "80%"),
                    ("batteryLevelRight", "100%"),
                    ("firmwareVersionLeft", "01.70"),
                    ("firmwareVersionRight", "01.70"),
                    ("twsStatus", "Connected"),
                ],
            },
        ];
        let dir = tempdir().expect("temporary directory");
        for case in cases {
            let mac = add_demo(dir.path(), case.model);
            let settings = list_settings(dir.path(), &mac, &[]);
            let mut ids = setting_ids(&settings);
            ids.sort_unstable();
            let mut wanted = case.ids.to_vec();
            wanted.sort_unstable();
            assert_eq!(
                wanted, ids,
                "{} lists the settings its confirmed state reports",
                case.model
            );
            for &(id, value) in case.rows {
                assert_eq!(
                    get_setting_json(dir.path(), &mac, id),
                    serde_json::json!({"type": "string", "value": value}),
                    "{} reports its confirmed {id}",
                    case.model
                );
            }
        }
    }

    /// The separate-identity families keep the controls their confirmed state reports. The Vortex confirms its
    /// ambient modes, auto power off, touch tone and two-channel curve; the Life Dot 2S and Liberty 2 Pro+ confirm
    /// their six button actions, acknowledge the reset and confirm their curve. The Liberty 2 Pro's custom gains
    /// are not part of its state, so its acknowledged curve keeps the confirmed zero curve and its buttons are read
    /// back as the state reports them: that model's virtual responder does not apply button writes, and the test
    /// claims no write the device never confirmed.
    #[test]
    fn the_separate_identity_families_keep_their_controls() {
        let dir = tempdir().expect("temporary directory");
        let curve = "10,-20,30,-40,50,-60,70,-80";
        let curve_json =
            serde_json::json!({"type": "i16Vec", "value": [10, -20, 30, -40, 50, -60, 70, -80]});

        // The Vortex: the modes, the power-off delay and the touch tone, then the two-channel curve.
        let mac = add_demo(dir.path(), A3031);
        let writes = [
            "ambientSoundMode=Transparency",
            "noiseCancelingMode=Indoor",
            "autoPowerOff=30m",
            "touchTone=false",
        ];
        let expected: Vec<(&str, serde_json::Value)> =
            writes.iter().map(|write| reported_after(write)).collect();
        let reads: Vec<&str> = expected.iter().map(|(id, _)| *id).collect();
        let values = write_and_read_back(dir.path(), &mac, &writes, &reads);
        assert_reported(&values, &expected);
        let write_curve = format!("volumeAdjustments={curve}");
        let values = write_and_read_back(
            dir.path(),
            &mac,
            &[write_curve.as_str()],
            &["volumeAdjustments"],
        );
        assert_eq!(
            values[0]["value"], curve_json,
            "the Vortex confirms its measured curve"
        );
        let values = write_and_read_back(
            dir.path(),
            &mac,
            &["customEqualizerProfile=+Parity"],
            &["customEqualizerProfile"],
        );
        assert_eq!(
            values[0]["value"],
            serde_json::json!({"type": "optionalString", "value": "Parity"}),
            "the Vortex reads its saved custom profile back by name"
        );

        // The Life Dot 2S and the Liberty 2 Pro+: six buttons, the acknowledged reset and the curve.
        let cycles: &[(&str, &[&str])] = &[
            (
                A3926,
                &[
                    "leftSinglePress=PlayPause",
                    "rightSinglePress=VolumeUp",
                    "leftDoublePress=NextSong",
                    "rightDoublePress=PreviousSong",
                    "leftLongPress=VoiceAssistant",
                    "rightLongPress=VolumeDown",
                ],
            ),
            (
                A3930,
                &[
                    "ambientSoundMode=Transparency",
                    "leftSinglePress=PlayPause",
                    "rightSinglePress=VolumeUp",
                    "leftDoublePress=NextSong",
                    "rightDoublePress=PreviousSong",
                    "leftLongPress=VoiceAssistant",
                    "rightLongPress=VolumeDown",
                ],
            ),
        ];
        for &(model, writes) in cycles {
            let mac = add_demo(dir.path(), model);
            let expected: Vec<(&str, serde_json::Value)> =
                writes.iter().map(|write| reported_after(write)).collect();
            let reads: Vec<&str> = expected.iter().map(|(id, _)| *id).collect();
            let values = write_and_read_back(dir.path(), &mac, writes, &reads);
            assert_reported(&values, &expected);
            let write_curve = format!("volumeAdjustments={curve}");
            let values = write_and_read_back(
                dir.path(),
                &mac,
                &[write_curve.as_str()],
                &["volumeAdjustments"],
            );
            assert_eq!(
                values[0]["value"], curve_json,
                "{model} confirms its measured curve"
            );
            let values = write_and_read_back(
                dir.path(),
                &mac,
                &["customEqualizerProfile=+Parity"],
                &["customEqualizerProfile"],
            );
            assert_eq!(
                values[0]["value"],
                serde_json::json!({"type": "optionalString", "value": "Parity"}),
                "{model} reads its saved custom profile back by name"
            );
            let output = run(
                dir.path(),
                &[
                    "device",
                    "--mac-address",
                    &mac,
                    "setting",
                    "--set",
                    "resetButtonsToDefault=true",
                ],
            );
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(output.status.success(), "{model} reset failed: {stdout}");
            assert!(
                stdout.contains("resetButtonsToDefault: accepted (acknowledged)"),
                "{model} acknowledges the reset: {stdout}"
            );
        }

        // The Liberty 2 Pro: the modes and the curve are exposed, the buttons read back, the custom curve is
        // acknowledged without an echo because the state carries preset curves only.
        let mac = add_demo(dir.path(), A3909);
        let settings = list_settings(dir.path(), &mac, &[]);
        for id in [
            "presetEqualizerProfile",
            "customEqualizerProfile",
            "volumeAdjustments",
            "leftDoublePress",
            "leftLongPress",
            "rightDoublePress",
            "rightLongPress",
        ] {
            assert!(
                setting_ids(&settings).contains(&id),
                "the Liberty 2 Pro lists {id}"
            );
        }
        for (id, value) in [
            ("leftDoublePress", "PreviousSong"),
            ("leftLongPress", "VolumeDown"),
            ("rightDoublePress", "NextSong"),
            ("rightLongPress", "VolumeUp"),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "optionalString", "value": value}),
                "the Liberty 2 Pro reads its confirmed {id}"
            );
        }
        let write_curve = "volumeAdjustments=6,-6,3,-3,0,12,-12,1".to_owned();
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--json",
                "--set",
                &write_curve,
                "--get",
                "volumeAdjustments",
            ],
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.success(),
            "the Liberty 2 Pro curve failed: {stderr}"
        );
        assert!(
            stderr.contains("volumeAdjustments: accepted (acknowledged)"),
            "{stderr}"
        );
        let values: serde_json::Value =
            serde_json::from_slice(&output.stdout).expect("the reads are JSON");
        assert_eq!(
            values[0]["value"],
            serde_json::json!({"type": "i16Vec", "value": [0, 0, 0, 0, 0, 0, 0, 0]}),
            "the Liberty 2 Pro state carries no custom gains to echo"
        );
    }

    /// The dual-state families list the exact catalog their confirmed state reports and read every information
    /// row it carries: both batteries, both firmware versions, and the P20i family's TWS status and host device.
    /// The P20i family also exposes its read-only curve, whose confirmed value is the factory table's.
    #[test]
    fn the_dual_state_families_list_and_read_their_confirmed_information() {
        struct Case {
            model: &'static str,
            ids: &'static [&'static str],
            rows: &'static [(&'static str, &'static str)],
        }
        let cases = [
            Case {
                model: A3944,
                ids: &[
                    "batteryLevelLeft",
                    "batteryLevelRight",
                    "customEqualizerProfile",
                    "presetEqualizerProfile",
                    "exportCustomEqualizerProfiles",
                    "exportCustomEqualizerProfilesOutput",
                    "firmwareVersionLeft",
                    "firmwareVersionRight",
                    "importCustomEqualizerProfiles",
                    "leftDoublePress",
                    "leftLongPress",
                    "leftSinglePress",
                    "rightDoublePress",
                    "rightLongPress",
                    "rightSinglePress",
                    "touchTone",
                    "twsStatus",
                    "volumeAdjustments",
                    "isChargingLeft",
                    "isChargingRight",
                ],
                rows: &[
                    ("batteryLevelLeft", "100%"),
                    ("batteryLevelRight", "100%"),
                    ("firmwareVersionLeft", "02.27"),
                    ("firmwareVersionRight", "02.27"),
                ],
            },
            Case {
                model: A3949,
                ids: &[
                    "batteryLevelLeft",
                    "batteryLevelRight",
                    "exportCustomEqualizerProfiles",
                    "exportCustomEqualizerProfilesOutput",
                    "firmwareVersionLeft",
                    "firmwareVersionRight",
                    "gamingMode",
                    "hostDevice",
                    "importCustomEqualizerProfiles",
                    "leftDoublePress",
                    "leftLongPress",
                    "leftSinglePress",
                    "presetEqualizerProfile",
                    "resetButtonsToDefault",
                    "rightDoublePress",
                    "rightLongPress",
                    "rightSinglePress",
                    "touchTone",
                    "twsStatus",
                    "volumeAdjustments",
                    "isChargingLeft",
                    "isChargingRight",
                ],
                rows: &[
                    ("batteryLevelLeft", "100%"),
                    ("batteryLevelRight", "80%"),
                    ("firmwareVersionLeft", "14.43"),
                    ("firmwareVersionRight", "14.43"),
                    ("twsStatus", "Connected"),
                    ("hostDevice", "Right"),
                ],
            },
        ];
        let dir = tempdir().expect("temporary directory");
        for case in cases {
            let mac = add_demo(dir.path(), case.model);
            let settings = list_settings(dir.path(), &mac, &[]);
            let mut ids = setting_ids(&settings);
            ids.sort_unstable();
            let mut wanted = case.ids.to_vec();
            wanted.sort_unstable();
            assert_eq!(
                wanted, ids,
                "{} lists the settings its confirmed state reports",
                case.model
            );
            for &(id, value) in case.rows {
                assert_eq!(
                    get_setting_json(dir.path(), &mac, id),
                    serde_json::json!({"type": "string", "value": value}),
                    "{} reports its confirmed {id}",
                    case.model
                );
            }
            assert_eq!(
                get_setting_json(dir.path(), &mac, "volumeAdjustments"),
                serde_json::json!({"type": "i16Vec", "value": [0, 0, 0, 0, 0, 0, 0, 0]}),
                "{} reports its confirmed curve",
                case.model
            );
        }
    }

    /// The dual-state families keep their controls. The Life P2 Mini's six buttons and touch tone are read back
    /// as the confirmed state reports them (its responder does not apply button or touch-tone writes) while its
    /// curve is a confirmed write; the P20i family confirms its gaming mode, touch tone and six buttons, accepts
    /// the reset and exposes its curve read-only: the core refuses the custom write before a frame.
    #[test]
    fn the_dual_state_families_keep_their_controls() {
        let dir = tempdir().expect("temporary directory");
        let curve = "10,-20,30,-40,50,-60,70,-80";
        let curve_json =
            serde_json::json!({"type": "i16Vec", "value": [10, -20, 30, -40, 50, -60, 70, -80]});

        let mac = add_demo(dir.path(), A3944);
        let settings = list_settings(dir.path(), &mac, &[]);
        for id in [
            "leftSinglePress",
            "rightSinglePress",
            "leftLongPress",
            "rightLongPress",
        ] {
            assert!(
                setting_ids(&settings).contains(&id),
                "the Life P2 Mini lists {id}"
            );
        }
        for (id, value) in [
            ("leftSinglePress", "VolumeUp"),
            ("rightSinglePress", "VolumeUp"),
            ("leftDoublePress", "PlayPause"),
            ("rightDoublePress", "PlayPause"),
            ("leftLongPress", "PreviousSong"),
            ("rightLongPress", "NextSong"),
            ("touchTone", "true"),
        ] {
            let reported = get_setting_json(dir.path(), &mac, id);
            let expected = if let Ok(boolean) = value.parse::<bool>() {
                serde_json::json!({"type": "bool", "value": boolean})
            } else {
                serde_json::json!({"type": "optionalString", "value": value})
            };
            assert_eq!(
                reported, expected,
                "the Life P2 Mini reads its confirmed {id}"
            );
        }
        let write_curve = format!("volumeAdjustments={curve}");
        let values = write_and_read_back(
            dir.path(),
            &mac,
            &[write_curve.as_str()],
            &["volumeAdjustments"],
        );
        assert_eq!(
            values[0]["value"], curve_json,
            "the Life P2 Mini confirms its curve"
        );

        let mac = add_demo(dir.path(), A3949);
        let writes = [
            "gamingMode=true",
            "touchTone=true",
            "leftSinglePress=PlayPause",
            "rightSinglePress=VolumeUp",
            "leftDoublePress=NextSong",
            "rightDoublePress=PreviousSong",
            "leftLongPress=VoiceAssistant",
            "rightLongPress=VolumeDown",
        ];
        let expected: Vec<(&str, serde_json::Value)> =
            writes.iter().map(|write| reported_after(write)).collect();
        let reads: Vec<&str> = expected.iter().map(|(id, _)| *id).collect();
        let values = write_and_read_back(dir.path(), &mac, &writes, &reads);
        assert_reported(&values, &expected);
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "resetButtonsToDefault=true",
            ],
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "the P20i family reset failed: {stdout}"
        );
        assert!(
            stdout.contains("resetButtonsToDefault: accepted (acknowledged)"),
            "{stdout}"
        );
        // The factory curve is readable, and the custom curve is refused before a frame.
        assert_eq!(
            get_setting_json(dir.path(), &mac, "volumeAdjustments"),
            serde_json::json!({"type": "i16Vec", "value": [0, 0, 0, 0, 0, 0, 0, 0]}),
            "the P20i family reports its confirmed curve"
        );
        let write_curve = format!("volumeAdjustments={curve}");
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                &write_curve,
            ],
        );
        assert_eq!(output.status.code(), Some(1));
        assert!(
            String::from_utf8_lossy(&output.stdout).contains("unsupported setting for A3949"),
            "the P20i family has no custom curve"
        );
    }

    /// The sleep earbuds list and read their information rows and the controls their device commands expose. The
    /// confirmed listening modes, noise canceling and sleep-audio choice are writes the responder confirms; the
    /// captured state supplies the battery, firmware, TWS and host rows, and the button block is read back as the
    /// state reports it because that responder does not apply button writes.
    #[test]
    fn the_sleep_earbuds_list_and_read_their_confirmed_information_and_controls() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), D1301);

        for (id, value) in [
            ("batteryLevelLeft", "100%"),
            ("batteryLevelRight", "100%"),
            ("firmwareVersionLeft", "01.91"),
            ("firmwareVersionRight", "01.91"),
            ("twsStatus", "Connected"),
            ("hostDevice", "Right"),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "string", "value": value}),
                "the sleep earbuds report their confirmed {id}"
            );
        }

        let settings = list_settings(dir.path(), &mac, &[]);
        for id in [
            "buttonsEnabled",
            "leftDoublePress",
            "rightDoublePress",
            "leftTriplePress",
            "rightTriplePress",
            "listeningMode",
            "defaultListeningMode",
            "noiseCanceling",
            "lowBatteryPrompt",
            "autoSwitchOnceAsleep",
            "resetButtonsToDefault",
        ] {
            assert!(
                setting_ids(&settings).contains(&id),
                "the sleep earbuds list {id}"
            );
        }
        assert_eq!(
            get_setting_json(dir.path(), &mac, "buttonsEnabled"),
            serde_json::json!({"type": "bool", "value": true})
        );
        assert_eq!(
            get_setting_json(dir.path(), &mac, "lowBatteryPrompt"),
            serde_json::json!({"type": "bool", "value": false})
        );
        for (id, value) in [
            ("leftDoublePress", "ChangeMode"),
            ("rightDoublePress", "NoiseCanceling"),
            ("leftTriplePress", "VolumeDown"),
            ("rightTriplePress", "VolumeUp"),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "optionalString", "value": value}),
                "the sleep earbuds read their confirmed {id}"
            );
        }

        let writes = [
            "listeningMode=Local",
            "defaultListeningMode=Local",
            "noiseCanceling=true",
            "autoSwitchOnceAsleep=PlayLocalAudio",
        ];
        let expected: Vec<(&str, serde_json::Value)> =
            writes.iter().map(|write| reported_after(write)).collect();
        let reads: Vec<&str> = expected.iter().map(|(id, _)| *id).collect();
        let values = write_and_read_back(dir.path(), &mac, &writes, &reads);
        assert_reported(&values, &expected);

        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "resetButtonsToDefault=true",
            ],
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "the sleep earbuds reset failed: {stdout}"
        );
        assert!(
            stdout.contains("resetButtonsToDefault: accepted (acknowledged)"),
            "{stdout}"
        );
    }

    /// Saves the confirmed curve as a named local profile and applies that saved profile.
    ///
    /// The models of the batch-4 fill report no stored profile name in their confirmed state, so the profile lives in
    /// local storage: the proof is the option the save adds to the catalog and the applied command that selects it,
    /// not an echoed name in the device state.
    fn save_and_apply_custom_profile(dir: &Path, mac: &str) {
        let output = run(
            dir,
            &[
                "device",
                "--mac-address",
                mac,
                "setting",
                "--set",
                "customEqualizerProfile=+Parity",
            ],
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "saving the profile failed: {stdout}"
        );
        assert!(
            stdout.contains("customEqualizerProfile: applied ("),
            "the model accepts the saved profile: {stdout}"
        );

        let settings = list_settings(dir, mac, &[]);
        let options: Vec<String> = settings["customEqualizerProfile"]["setting"]["options"]
            .as_array()
            .expect("the custom profile options")
            .iter()
            .map(|option| option.as_str().expect("a profile name").to_owned())
            .collect();
        assert!(
            options.contains(&"Parity".to_owned()),
            "the saved profile is listed: {options:?}"
        );

        let output = run(
            dir,
            &[
                "device",
                "--mac-address",
                mac,
                "setting",
                "--set",
                "customEqualizerProfile=Parity",
            ],
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "applying the saved profile failed: {stdout}"
        );
        assert!(
            stdout.contains("customEqualizerProfile: applied ("),
            "the model applies its saved profile: {stdout}"
        );
    }

    /// Saves the confirmed curve as a named local profile without applying it.
    ///
    /// The batch-six six-byte dual responders do not echo their equalizer write, so the proof is the applied save
    /// and the profile option it adds to the catalog; applying a saved profile stays with the models whose responder
    /// echoes the curve.
    fn save_custom_profile(dir: &Path, mac: &str) {
        let output = run(
            dir,
            &[
                "device",
                "--mac-address",
                mac,
                "setting",
                "--set",
                "customEqualizerProfile=+Parity",
            ],
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "saving the profile failed: {stdout}"
        );
        assert!(
            stdout.contains("customEqualizerProfile: applied ("),
            "the model accepts the saved profile: {stdout}"
        );

        let settings = list_settings(dir, mac, &[]);
        let options: Vec<String> = settings["customEqualizerProfile"]["setting"]["options"]
            .as_array()
            .expect("the custom profile options")
            .iter()
            .map(|option| option.as_str().expect("a profile name").to_owned())
            .collect();
        assert!(
            options.contains(&"Parity".to_owned()),
            "the saved profile is listed: {options:?}"
        );
    }

    /// The AeroClip lists and reads its own confirmed paired state and keeps the curve, the button block, the
    /// connectivity and prompt flags and a saved profile through the device commands.
    #[test]
    fn the_dual_with_peers_family_reads_and_controls_its_confirmed_state() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3388);

        let settings = list_settings(dir.path(), &mac, &[]);
        let mut ids = setting_ids(&settings);
        ids.sort_unstable();
        let mut wanted = vec![
            "batteryLevelLeft",
            "batteryLevelRight",
            "buttonsEnabled",
            "caseBatteryLevel",
            "customEqualizerProfile",
            "presetEqualizerProfile",
            "dualConnections",
            "exportCustomEqualizerProfiles",
            "exportCustomEqualizerProfilesOutput",
            "firmwareVersionLeft",
            "firmwareVersionRight",
            "importCustomEqualizerProfiles",
            "leftDoublePress",
            "leftTriplePress",
            "lowBatteryPrompt",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightTriplePress",
            "twsStatus",
            "volumeAdjustments",
            "hostDevice",
            "touchTone",
        ];
        wanted.sort_unstable();
        assert_eq!(
            wanted, ids,
            "the AeroClip lists the settings its confirmed state reports"
        );

        for (id, value) in [
            ("batteryLevelLeft", "90%"),
            ("batteryLevelRight", "90%"),
            ("caseBatteryLevel", "80%"),
            ("firmwareVersionLeft", "01.49"),
            ("firmwareVersionRight", "01.49"),
            ("twsStatus", "Connected"),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "string", "value": value}),
                "the AeroClip reports its confirmed {id}"
            );
        }
        assert_eq!(
            get_setting_json(dir.path(), &mac, "volumeAdjustments"),
            serde_json::json!({"type": "i16Vec", "value": [-30, 20, 40, 40, 30, 20, 0, -20]}),
            "the AeroClip reports its confirmed curve"
        );
        for (id, value) in [
            ("leftDoublePress", "PlayPause"),
            ("rightDoublePress", "PlayPause"),
            ("leftTriplePress", "PreviousSong"),
            ("rightTriplePress", "NextSong"),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "optionalString", "value": value}),
                "the AeroClip reads its confirmed {id}"
            );
        }
        for (id, value) in [
            ("buttonsEnabled", true),
            ("dualConnections", true),
            ("lowBatteryPrompt", true),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "bool", "value": value}),
                "the AeroClip reads its confirmed {id}"
            );
        }

        let writes = [
            "buttonsEnabled=false",
            "leftDoublePress=VolumeUp",
            "rightDoublePress=VolumeDown",
            "leftTriplePress=VoiceAssistant",
            "rightTriplePress=VoiceAssistant",
            "dualConnections=false",
            "lowBatteryPrompt=false",
        ];
        let expected: Vec<(&str, serde_json::Value)> =
            writes.iter().map(|write| reported_after(write)).collect();
        let reads: Vec<&str> = expected.iter().map(|(id, _)| *id).collect();
        let values = write_and_read_back(dir.path(), &mac, &writes, &reads);
        assert_reported(&values, &expected);

        let curve = "10,-20,30,-40,50,-60,70,-80";
        let curve_json =
            serde_json::json!({"type": "i16Vec", "value": [10, -20, 30, -40, 50, -60, 70, -80]});
        let write_curve = format!("volumeAdjustments={curve}");
        let values = write_and_read_back(
            dir.path(),
            &mac,
            &[write_curve.as_str()],
            &["volumeAdjustments"],
        );
        assert_eq!(
            values[0]["value"], curve_json,
            "the AeroClip confirms its curve"
        );

        save_and_apply_custom_profile(dir.path(), &mac);

        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "resetButtonsToDefault=true",
            ],
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "the AeroClip reset failed: {stdout}"
        );
        assert!(
            stdout.contains("resetButtonsToDefault: accepted (acknowledged)"),
            "{stdout}"
        );
    }

    /// The two batch-4 dual-state families list and read their own confirmed information and controls. The button
    /// block and the touch tone are read back as the state reports them: these virtual responders do not apply those
    /// writes, so the test claims the catalog and the confirmed reads, not a write the device never confirmed.
    #[test]
    fn the_dual_state_batch_four_families_read_their_confirmed_state() {
        let dir = tempdir().expect("temporary directory");
        let curve = "10,-20,30,-40,50,-60,70,-80";
        let curve_json =
            serde_json::json!({"type": "i16Vec", "value": [10, -20, 30, -40, 50, -60, 70, -80]});

        // The A3948 keeps one curve and a six-button block; its capture assigns four of the six actions.
        let mac = add_demo(dir.path(), A3948);
        let settings = list_settings(dir.path(), &mac, &[]);
        let mut ids = setting_ids(&settings);
        ids.sort_unstable();
        let mut wanted = vec![
            "batteryLevelLeft",
            "batteryLevelRight",
            "customEqualizerProfile",
            "presetEqualizerProfile",
            "exportCustomEqualizerProfiles",
            "exportCustomEqualizerProfilesOutput",
            "firmwareVersionLeft",
            "firmwareVersionRight",
            "importCustomEqualizerProfiles",
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
            "touchTone",
            "twsStatus",
            "volumeAdjustments",
            "hostDevice",
            "isChargingLeft",
            "isChargingRight",
        ];
        wanted.sort_unstable();
        assert_eq!(
            wanted, ids,
            "the A3948 lists the settings its confirmed state reports"
        );
        for (id, value) in [
            ("batteryLevelLeft", "100%"),
            ("batteryLevelRight", "100%"),
            ("firmwareVersionLeft", "24.56"),
            ("firmwareVersionRight", "24.56"),
            ("twsStatus", "Connected"),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "string", "value": value}),
                "the A3948 reports its confirmed {id}"
            );
        }
        assert_eq!(
            get_setting_json(dir.path(), &mac, "volumeAdjustments"),
            serde_json::json!({"type": "i16Vec", "value": [40, 30, 10, 0, 0, 0, 0, 0]}),
            "the A3948 reports its confirmed curve"
        );
        for (id, value) in [
            ("leftSinglePress", Some("PlayPause")),
            ("rightSinglePress", Some("VolumeUp")),
            ("leftDoublePress", None),
            ("rightDoublePress", None),
            ("leftLongPress", Some("VolumeDown")),
            ("rightLongPress", None),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "optionalString", "value": value}),
                "the A3948 reads its confirmed {id}"
            );
        }
        assert_eq!(
            get_setting_json(dir.path(), &mac, "touchTone"),
            serde_json::json!({"type": "bool", "value": true}),
            "the A3948 reads its confirmed touch tone"
        );
        let write_curve = format!("volumeAdjustments={curve}");
        let values = write_and_read_back(
            dir.path(),
            &mac,
            &[write_curve.as_str()],
            &["volumeAdjustments"],
        );
        assert_eq!(
            values[0]["value"], curve_json,
            "the A3948 confirms its curve"
        );
        save_and_apply_custom_profile(dir.path(), &mac);

        // The A3945 adds the charging case and the gaming, wearing-detection and touch-tone controls; its capture
        // assigns no button action, so the six buttons are listed with the confirmed empty selection.
        let mac = add_demo(dir.path(), A3945);
        let settings = list_settings(dir.path(), &mac, &[]);
        let mut ids = setting_ids(&settings);
        ids.sort_unstable();
        let mut wanted = vec![
            "batteryLevelLeft",
            "batteryLevelRight",
            "caseBatteryLevel",
            "customEqualizerProfile",
            "presetEqualizerProfile",
            "exportCustomEqualizerProfiles",
            "exportCustomEqualizerProfilesOutput",
            "firmwareVersionLeft",
            "firmwareVersionRight",
            "gamingMode",
            "importCustomEqualizerProfiles",
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
            "touchTone",
            "twsStatus",
            "volumeAdjustments",
            "wearingDetection",
            "hostDevice",
            "isChargingLeft",
            "isChargingRight",
        ];
        wanted.sort_unstable();
        assert_eq!(
            wanted, ids,
            "the A3945 lists the settings its confirmed state reports"
        );
        for (id, value) in [
            ("batteryLevelLeft", "0%"),
            ("batteryLevelRight", "0%"),
            ("caseBatteryLevel", "0%"),
            ("firmwareVersionLeft", "00.00"),
            ("firmwareVersionRight", "00.00"),
            ("twsStatus", "Connected"),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "string", "value": value}),
                "the A3945 reports its confirmed {id}"
            );
        }
        for id in [
            "leftSinglePress",
            "rightSinglePress",
            "leftDoublePress",
            "rightDoublePress",
            "leftLongPress",
            "rightLongPress",
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "optionalString", "value": null}),
                "the A3945 lists its confirmed {id}"
            );
        }
        assert_eq!(
            get_setting_json(dir.path(), &mac, "touchTone"),
            serde_json::json!({"type": "bool", "value": false}),
            "the A3945 reads its confirmed touch tone"
        );
        let writes = ["gamingMode=true", "wearingDetection=true"];
        let expected: Vec<(&str, serde_json::Value)> =
            writes.iter().map(|write| reported_after(write)).collect();
        let reads: Vec<&str> = expected.iter().map(|(id, _)| *id).collect();
        let values = write_and_read_back(dir.path(), &mac, &writes, &reads);
        assert_reported(&values, &expected);
        let values = write_and_read_back(
            dir.path(),
            &mac,
            &[write_curve.as_str()],
            &["volumeAdjustments"],
        );
        assert_eq!(
            values[0]["value"], curve_json,
            "the A3945 confirms its curve"
        );
        save_and_apply_custom_profile(dir.path(), &mac);

        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "resetButtonsToDefault=true",
            ],
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "the A3945 reset failed: {stdout}");
        assert!(
            stdout.contains("resetButtonsToDefault: accepted (acknowledged)"),
            "{stdout}"
        );
    }

    /// The batch-4 DRC separate-identity families confirm their ambient modes and sub-modes, touch tone, power-off
    /// delay, two-channel curve and saved profile. The button block is not listed: the captured reference reports
    /// every button disabled, and the shared catalog keeps a disabled button hidden, so those cells stay open.
    #[test]
    fn the_drc_separate_identity_families_confirm_their_ambient_controls() {
        let dir = tempdir().expect("temporary directory");
        let curve = "10,-20,30,-40,50,-60,70,-80";
        let curve_json =
            serde_json::json!({"type": "i16Vec", "value": [10, -20, 30, -40, 50, -60, 70, -80]});

        for model in [A3931, A3935] {
            let mac = add_demo(dir.path(), model);
            let settings = list_settings(dir.path(), &mac, &[]);
            let mut ids = setting_ids(&settings);
            ids.sort_unstable();
            let mut wanted = vec![
                "ambientSoundMode",
                "autoPowerOff",
                "batteryLevelLeft",
                "batteryLevelRight",
                "customEqualizerProfile",
                "presetEqualizerProfile",
                "exportCustomEqualizerProfiles",
                "exportCustomEqualizerProfilesOutput",
                "firmwareVersionLeft",
                "firmwareVersionRight",
                "importCustomEqualizerProfiles",
                "noiseCancelingMode",
                "resetButtonsToDefault",
                "touchTone",
                "transparencyMode",
                "twsStatus",
                "volumeAdjustments",
                "hostDevice",
                "isChargingLeft",
                "isChargingRight",
            ];
            wanted.sort_unstable();
            assert_eq!(
                wanted, ids,
                "{model} lists the settings its confirmed state reports"
            );
            for (id, value) in [
                ("batteryLevelLeft", "0%"),
                ("batteryLevelRight", "0%"),
                ("firmwareVersionLeft", "00.00"),
                ("firmwareVersionRight", "00.00"),
                ("twsStatus", "Connected"),
            ] {
                assert_eq!(
                    get_setting_json(dir.path(), &mac, id),
                    serde_json::json!({"type": "string", "value": value}),
                    "{model} reports its confirmed {id}"
                );
            }
            for (id, value) in [
                ("ambientSoundMode", "NoiseCanceling"),
                ("noiseCancelingMode", "Transport"),
                ("transparencyMode", "VocalMode"),
                ("autoPowerOff", "disabled"),
            ] {
                assert_eq!(
                    get_setting_json(dir.path(), &mac, id),
                    serde_json::json!({"type": "string", "value": value}),
                    "{model} reads its confirmed {id}"
                );
            }
            assert_eq!(
                get_setting_json(dir.path(), &mac, "touchTone"),
                serde_json::json!({"type": "bool", "value": false}),
                "{model} reads its confirmed touch tone"
            );

            let writes = [
                "ambientSoundMode=Transparency",
                "noiseCancelingMode=Indoor",
                "transparencyMode=FullyTransparent",
                "touchTone=true",
                "autoPowerOff=30m",
            ];
            let expected: Vec<(&str, serde_json::Value)> =
                writes.iter().map(|write| reported_after(write)).collect();
            let reads: Vec<&str> = expected.iter().map(|(id, _)| *id).collect();
            let values = write_and_read_back(dir.path(), &mac, &writes, &reads);
            assert_reported(&values, &expected);
            let write_curve = format!("volumeAdjustments={curve}");
            let values = write_and_read_back(
                dir.path(),
                &mac,
                &[write_curve.as_str()],
                &["volumeAdjustments"],
            );
            assert_eq!(
                values[0]["value"], curve_json,
                "{model} confirms its user curve"
            );
            save_and_apply_custom_profile(dir.path(), &mac);

            let output = run(
                dir.path(),
                &[
                    "device",
                    "--mac-address",
                    &mac,
                    "setting",
                    "--set",
                    "resetButtonsToDefault=true",
                ],
            );
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(output.status.success(), "{model} reset failed: {stdout}");
            assert!(
                stdout.contains("resetButtonsToDefault: accepted (acknowledged)"),
                "{model}: {stdout}"
            );
        }
    }

    /// The Space Q45 confirms its ambient mode, the mode-cycle flags, the curve, the double-press action, the
    /// high-volume limiter, multipoint, the prompt flags, LDAC and the power-off delay through the device commands.
    /// The pressed-element row is not listed: the modular catalog has no single-press setting, and the packed manual
    /// levels stay out of the catalog as well, so those cells stay open.
    #[test]
    fn the_single_with_peers_family_confirms_its_mode_controls() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3040);

        let settings = list_settings(dir.path(), &mac, &[]);
        let mut ids = setting_ids(&settings);
        ids.sort_unstable();
        let mut wanted = vec![
            "ambientSoundMode",
            "autoPowerOff",
            "batteryLevel",
            "customEqualizerProfile",
            "presetEqualizerProfile",
            "doublePress",
            "dualConnections",
            "exportCustomEqualizerProfiles",
            "exportCustomEqualizerProfilesOutput",
            "firmwareVersion",
            "importCustomEqualizerProfiles",
            "ldac",
            "limitHighVolume",
            "limitHighVolumeDbLimit",
            "limitHighVolumeRefreshRate",
            "lowBatteryPrompt",
            "noiseCancelingModeInCycle",
            "normalModeInCycle",
            "transparencyModeInCycle",
            "voicePrompt",
            "volumeAdjustments",
            "manualNoiseCanceling",
            "manualTransparency",
            "noiseCancelingMode",
            "singlePress",
            "transparencyMode",
            "windNoiseSuppression",
        ];
        wanted.sort_unstable();
        assert_eq!(
            wanted, ids,
            "the Space Q45 lists the settings its confirmed state reports"
        );

        for (id, value) in [("batteryLevel", "60%"), ("firmwareVersion", "02.34")] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "string", "value": value}),
                "the Space Q45 reports its confirmed {id}"
            );
        }
        assert_eq!(
            get_setting_json(dir.path(), &mac, "volumeAdjustments"),
            serde_json::json!({"type": "i16Vec", "value": [30, 20, -10, -10, 10, 30, 40, 50]}),
            "the Space Q45 reports its confirmed curve"
        );

        let curve = "10,-20,30,-40,50,-60,70,-80";
        let writes = [
            "ambientSoundMode=Transparency",
            "doublePress=BassUp",
            "normalModeInCycle=false",
            "transparencyModeInCycle=false",
            "noiseCancelingModeInCycle=false",
            "limitHighVolume=true",
            "limitHighVolumeDbLimit=85",
            "limitHighVolumeRefreshRate=10s",
            "dualConnections=false",
            "voicePrompt=false",
            "lowBatteryPrompt=false",
            "ldac=true",
            "autoPowerOff=60m",
        ];
        let mut expected: Vec<(&str, serde_json::Value)> =
            writes.iter().map(|write| reported_after(write)).collect();
        let write_curve = format!("volumeAdjustments={curve}");
        expected.push((
            "volumeAdjustments",
            serde_json::json!({"type": "i16Vec", "value": [10, -20, 30, -40, 50, -60, 70, -80]}),
        ));
        let mut writes_with_curve = writes.to_vec();
        writes_with_curve.push(write_curve.as_str());
        let reads: Vec<&str> = expected.iter().map(|(id, _)| *id).collect();
        let values = write_and_read_back(dir.path(), &mac, &writes_with_curve, &reads);
        assert_reported(&values, &expected);

        save_and_apply_custom_profile(dir.path(), &mac);
    }

    /// The batch-five dual-with-peers families list and read their own confirmed paired state and keep the button
    /// block, the connectivity and prompt flags, the user curve and a saved profile through the device commands. The
    /// C30i adds the charging case and the call gestures, the V20i the volume balance and the gaming mode, the C50i
    /// the LDAC toggle and the power-off delay.
    #[test]
    fn the_dual_with_peers_batch_five_families_read_and_control_their_confirmed_state() {
        let dir = tempdir().expect("temporary directory");
        let curve = "10,-20,30,-40,50,-60,70,-80";
        let curve_json =
            serde_json::json!({"type": "i16Vec", "value": [10, -20, 30, -40, 50, -60, 70, -80]});

        // The C30i: two batteries, the charging case, the paired firmware pair and the call gestures.
        let mac = add_demo(dir.path(), A3330);
        let settings = list_settings(dir.path(), &mac, &[]);
        let mut ids = setting_ids(&settings);
        ids.sort_unstable();
        let mut wanted = vec![
            "batteryLevelLeft",
            "batteryLevelRight",
            "buttonsEnabled",
            "caseBatteryLevel",
            "customEqualizerProfile",
            "presetEqualizerProfile",
            "dualConnections",
            "exportCustomEqualizerProfiles",
            "exportCustomEqualizerProfilesOutput",
            "firmwareVersionLeft",
            "firmwareVersionRight",
            "importCustomEqualizerProfiles",
            "leftDoublePress",
            "leftDoublePressDuringCall",
            "leftLongPress",
            "leftLongPressDuringCall",
            "leftTriplePress",
            "lowBatteryPrompt",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightDoublePressDuringCall",
            "rightLongPress",
            "rightLongPressDuringCall",
            "rightTriplePress",
            "twsStatus",
            "volumeAdjustments",
            "hostDevice",
            "touchTone",
        ];
        wanted.sort_unstable();
        assert_eq!(
            wanted, ids,
            "the C30i lists the settings its confirmed state reports"
        );
        for (id, value) in [
            ("batteryLevelLeft", "100%"),
            ("batteryLevelRight", "100%"),
            ("caseBatteryLevel", "40%"),
            ("firmwareVersionLeft", "04.27"),
            ("firmwareVersionRight", "04.27"),
            ("twsStatus", "Connected"),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "string", "value": value}),
                "the C30i reports its confirmed {id}"
            );
        }
        assert_eq!(
            get_setting_json(dir.path(), &mac, "volumeAdjustments"),
            serde_json::json!({"type": "i16Vec", "value": [11, 15, 16, 11, 4, 0, 0, 0]}),
            "the C30i reports its confirmed curve"
        );
        for (id, value) in [
            ("buttonsEnabled", true),
            ("dualConnections", false),
            ("lowBatteryPrompt", true),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "bool", "value": value}),
                "the C30i reads its confirmed {id}"
            );
        }
        for (id, value) in [
            ("leftDoublePress", Some("VolumeDown")),
            ("rightDoublePress", Some("VolumeUp")),
            ("leftTriplePress", Some("NextSong")),
            ("rightTriplePress", Some("NextSong")),
            ("leftLongPress", Some("PlayPause")),
            ("rightLongPress", Some("PlayPause")),
            ("leftDoublePressDuringCall", Some("AnswerCall")),
            ("rightDoublePressDuringCall", Some("AnswerCall")),
            ("leftLongPressDuringCall", Some("DeclineCall")),
            ("rightLongPressDuringCall", Some("DeclineCall")),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "optionalString", "value": value}),
                "the C30i reads its confirmed {id}"
            );
        }
        let writes = [
            "buttonsEnabled=false",
            "leftDoublePress=VolumeUp",
            "rightDoublePress=VolumeDown",
            "leftTriplePress=VoiceAssistant",
            "rightTriplePress=VoiceAssistant",
            "leftLongPress=VolumeUp",
            "rightLongPress=VolumeDown",
            "leftDoublePressDuringCall=DeclineCall",
            "rightDoublePressDuringCall=DeclineCall",
            "leftLongPressDuringCall=AnswerCall",
            "rightLongPressDuringCall=AnswerCall",
            "dualConnections=false",
            "lowBatteryPrompt=false",
        ];
        let expected: Vec<(&str, serde_json::Value)> =
            writes.iter().map(|write| reported_after(write)).collect();
        let reads: Vec<&str> = expected.iter().map(|(id, _)| *id).collect();
        let values = write_and_read_back(dir.path(), &mac, &writes, &reads);
        assert_reported(&values, &expected);
        let write_curve = format!("volumeAdjustments={curve}");
        let values = write_and_read_back(
            dir.path(),
            &mac,
            &[write_curve.as_str()],
            &["volumeAdjustments"],
        );
        assert_eq!(
            values[0]["value"], curve_json,
            "the C30i confirms its curve"
        );
        save_and_apply_custom_profile(dir.path(), &mac);
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "resetButtonsToDefault=true",
            ],
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "the C30i reset failed: {stdout}");
        assert!(
            stdout.contains("resetButtonsToDefault: accepted (acknowledged)"),
            "{stdout}"
        );

        // The V20i: eight button actions, the volume balance, the confirmed lights, the gaming mode and the prompt.
        let mac = add_demo(dir.path(), A3876);
        let settings = list_settings(dir.path(), &mac, &[]);
        let mut ids = setting_ids(&settings);
        ids.sort_unstable();
        let mut wanted = vec![
            "autoLightsOffMinutes",
            "autoPowerOff",
            "batteryLevelLeft",
            "batteryLevelRight",
            "customEqualizerProfile",
            "presetEqualizerProfile",
            "dualConnections",
            "exportCustomEqualizerProfiles",
            "exportCustomEqualizerProfilesOutput",
            "firmwareVersionLeft",
            "firmwareVersionRight",
            "gamingMode",
            "importCustomEqualizerProfiles",
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "leftTriplePress",
            "lightsBrightness",
            "lightsColor",
            "lightsEnabled",
            "lightsMode",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
            "rightTriplePress",
            "twsStatus",
            "voicePrompt",
            "volumeAdjustments",
            "volumeBalance",
            "hostDevice",
        ];
        wanted.sort_unstable();
        assert_eq!(
            wanted, ids,
            "the V20i lists the settings its confirmed state reports"
        );
        for (id, value) in [
            ("batteryLevelLeft", "60%"),
            ("batteryLevelRight", "100%"),
            ("firmwareVersionLeft", "03.15"),
            ("firmwareVersionRight", "03.15"),
            ("twsStatus", "Connected"),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "string", "value": value}),
                "the V20i reports its confirmed {id}"
            );
        }
        assert_eq!(
            get_setting_json(dir.path(), &mac, "volumeAdjustments"),
            serde_json::json!({"type": "i16Vec", "value": [0, 0, 0, 0, 0, 0, 0, 0]}),
            "the V20i reports its confirmed curve"
        );
        for (id, value) in [
            ("leftSinglePress", None),
            ("rightSinglePress", Some("PlayPause")),
            ("leftDoublePress", Some("NextSong")),
            ("rightDoublePress", Some("NextSong")),
            ("leftTriplePress", None),
            ("rightTriplePress", Some("VoiceAssistant")),
            ("leftLongPress", None),
            ("rightLongPress", Some("VolumeUp")),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "optionalString", "value": value}),
                "the V20i reads its confirmed {id}"
            );
        }
        for (id, value) in [
            ("dualConnections", true),
            ("gamingMode", false),
            ("voicePrompt", true),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "bool", "value": value}),
                "the V20i reads its confirmed {id}"
            );
        }
        assert_eq!(
            get_setting_json(dir.path(), &mac, "volumeBalance"),
            serde_json::json!({"type": "i32", "value": 0}),
            "the V20i reports its confirmed volume balance"
        );
        assert_eq!(
            get_setting_json(dir.path(), &mac, "autoPowerOff"),
            serde_json::json!({"type": "string", "value": "30m"}),
            "the V20i reports its confirmed power-off delay"
        );
        let writes = [
            "leftSinglePress=VolumeUp",
            "rightSinglePress=VolumeDown",
            "leftDoublePress=VolumeUp",
            "rightDoublePress=VolumeDown",
            "leftTriplePress=VoiceAssistant",
            "rightTriplePress=VoiceAssistant",
            "leftLongPress=VolumeUp",
            "rightLongPress=VolumeDown",
            "dualConnections=false",
            "autoPowerOff=60m",
            "voicePrompt=false",
            "gamingMode=true",
            "volumeBalance=5",
        ];
        let expected: Vec<(&str, serde_json::Value)> =
            writes.iter().map(|write| reported_after(write)).collect();
        let reads: Vec<&str> = expected.iter().map(|(id, _)| *id).collect();
        let values = write_and_read_back(dir.path(), &mac, &writes, &reads);
        assert_reported(&values, &expected);
        let values = write_and_read_back(
            dir.path(),
            &mac,
            &[write_curve.as_str()],
            &["volumeAdjustments"],
        );
        assert_eq!(
            values[0]["value"], curve_json,
            "the V20i confirms its curve"
        );
        save_and_apply_custom_profile(dir.path(), &mac);
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "resetButtonsToDefault=true",
            ],
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "the V20i reset failed: {stdout}");
        assert!(
            stdout.contains("resetButtonsToDefault: accepted (acknowledged)"),
            "{stdout}"
        );

        // The C50i: the eight button actions, the enable flag, LDAC, the prompt and the power-off delay.
        let mac = add_demo(dir.path(), D1101);
        let settings = list_settings(dir.path(), &mac, &[]);
        let mut ids = setting_ids(&settings);
        ids.sort_unstable();
        let mut wanted = vec![
            "autoPowerOff",
            "batteryLevelLeft",
            "batteryLevelRight",
            "buttonsEnabled",
            "customEqualizerProfile",
            "presetEqualizerProfile",
            "dualConnections",
            "exportCustomEqualizerProfiles",
            "exportCustomEqualizerProfilesOutput",
            "firmwareVersionLeft",
            "firmwareVersionRight",
            "importCustomEqualizerProfiles",
            "ldac",
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "leftTriplePress",
            "lowBatteryPrompt",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
            "rightTriplePress",
            "twsStatus",
            "volumeAdjustments",
            "hostDevice",
        ];
        wanted.sort_unstable();
        assert_eq!(
            wanted, ids,
            "the C50i lists the settings its confirmed state reports"
        );
        for (id, value) in [
            ("batteryLevelLeft", "100%"),
            ("batteryLevelRight", "10%"),
            ("firmwareVersionLeft", "01.28"),
            ("firmwareVersionRight", "01.28"),
            ("twsStatus", "Connected"),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "string", "value": value}),
                "the C50i reports its confirmed {id}"
            );
        }
        assert_eq!(
            get_setting_json(dir.path(), &mac, "volumeAdjustments"),
            serde_json::json!({"type": "i16Vec", "value": [40, 0, 0, 0, 0, 0, 0, 0]}),
            "the C50i reports its confirmed curve"
        );
        for (id, value) in [
            ("leftSinglePress", Some("PlayPause")),
            ("rightSinglePress", Some("PlayPause")),
            ("leftDoublePress", Some("PreviousSong")),
            ("rightDoublePress", Some("NextSong")),
            ("leftTriplePress", None),
            ("rightTriplePress", None),
            ("leftLongPress", Some("VolumeDown")),
            ("rightLongPress", Some("VolumeUp")),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "optionalString", "value": value}),
                "the C50i reads its confirmed {id}"
            );
        }
        for (id, value) in [
            ("buttonsEnabled", true),
            ("dualConnections", true),
            ("ldac", false),
            ("lowBatteryPrompt", true),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "bool", "value": value}),
                "the C50i reads its confirmed {id}"
            );
        }
        assert_eq!(
            get_setting_json(dir.path(), &mac, "autoPowerOff"),
            serde_json::json!({"type": "string", "value": "30m"}),
            "the C50i reports its confirmed power-off delay"
        );
        let writes = [
            "buttonsEnabled=false",
            "leftSinglePress=VolumeUp",
            "rightSinglePress=VolumeDown",
            "leftDoublePress=PreviousSong",
            "rightDoublePress=NextSong",
            "leftTriplePress=VoiceAssistant",
            "rightTriplePress=VoiceAssistant",
            "leftLongPress=VolumeDown",
            "rightLongPress=VolumeUp",
            "dualConnections=false",
            "lowBatteryPrompt=false",
            "ldac=true",
            "autoPowerOff=60m",
        ];
        let expected: Vec<(&str, serde_json::Value)> =
            writes.iter().map(|write| reported_after(write)).collect();
        let reads: Vec<&str> = expected.iter().map(|(id, _)| *id).collect();
        let values = write_and_read_back(dir.path(), &mac, &writes, &reads);
        assert_reported(&values, &expected);
        let values = write_and_read_back(
            dir.path(),
            &mac,
            &[write_curve.as_str()],
            &["volumeAdjustments"],
        );
        assert_eq!(
            values[0]["value"], curve_json,
            "the C50i confirms its curve"
        );
        save_and_apply_custom_profile(dir.path(), &mac);
    }

    /// The batch-five separate-identity family lists and reads its own confirmed state: both per-earbud batteries and
    /// firmware versions, the TWS status, the ambient and registered sub-mode settings, and the six-button block with
    /// its touch tone. The test keeps to the catalog the confirmed state reports.
    #[test]
    fn the_separate_identity_batch_five_family_controls_its_confirmed_state() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3951);
        let curve = "10,-20,30,-40,50,-60,70,-80";
        let curve_json =
            serde_json::json!({"type": "i16Vec", "value": [10, -20, 30, -40, 50, -60, 70, -80]});

        let settings = list_settings(dir.path(), &mac, &[]);
        let mut ids = setting_ids(&settings);
        ids.sort_unstable();
        let mut wanted = vec![
            "ambientSoundMode",
            "batteryLevelLeft",
            "batteryLevelRight",
            "customEqualizerProfile",
            "customNoiseCanceling",
            "presetEqualizerProfile",
            "exportCustomEqualizerProfiles",
            "exportCustomEqualizerProfilesOutput",
            "firmwareVersionLeft",
            "firmwareVersionRight",
            "importCustomEqualizerProfiles",
            "ldac",
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "noiseCancelingMode",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
            "touchTone",
            "transparencyMode",
            "twsStatus",
            "volumeAdjustments",
            "wearingDetection",
            "hostDevice",
            "isChargingLeft",
            "isChargingRight",
        ];
        wanted.sort_unstable();
        assert_eq!(
            wanted, ids,
            "the A3951 lists the settings its confirmed state reports"
        );
        for (id, value) in [
            ("batteryLevelLeft", "100%"),
            ("batteryLevelRight", "40%"),
            ("firmwareVersionLeft", "01.80"),
            ("firmwareVersionRight", "01.80"),
            ("twsStatus", "Connected"),
            ("ambientSoundMode", "Normal"),
            ("noiseCancelingMode", "Transport"),
            ("transparencyMode", "VocalMode"),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "string", "value": value}),
                "the A3951 reports its confirmed {id}"
            );
        }
        assert_eq!(
            get_setting_json(dir.path(), &mac, "volumeAdjustments"),
            serde_json::json!({"type": "i16Vec", "value": [-100, -50, 0, 50, 100, -20, 20, 40]}),
            "the A3951 reports its confirmed curve"
        );
        assert_eq!(
            get_setting_json(dir.path(), &mac, "customNoiseCanceling"),
            serde_json::json!({"type": "i32", "value": 0}),
            "the A3951 reports its confirmed custom noise-canceling level"
        );
        for id in [
            "leftSinglePress",
            "rightSinglePress",
            "leftDoublePress",
            "rightDoublePress",
            "leftLongPress",
            "rightLongPress",
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "optionalString", "value": "VolumeUp"}),
                "the A3951 reads its confirmed {id}"
            );
        }
        for (id, value) in [
            ("touchTone", false),
            ("ldac", true),
            ("wearingDetection", true),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "bool", "value": value}),
                "the A3951 reads its confirmed {id}"
            );
        }
        let writes = [
            "ambientSoundMode=NoiseCanceling",
            "noiseCancelingMode=Indoor",
            "transparencyMode=FullyTransparent",
            "customNoiseCanceling=10",
            "leftSinglePress=NextSong",
            "rightSinglePress=NextSong",
            "leftDoublePress=NextSong",
            "rightDoublePress=NextSong",
            "leftLongPress=NextSong",
            "rightLongPress=NextSong",
            "touchTone=true",
            "wearingDetection=false",
            "ldac=false",
        ];
        let expected: Vec<(&str, serde_json::Value)> =
            writes.iter().map(|write| reported_after(write)).collect();
        let reads: Vec<&str> = expected.iter().map(|(id, _)| *id).collect();
        let values = write_and_read_back(dir.path(), &mac, &writes, &reads);
        assert_reported(&values, &expected);
        let write_curve = format!("volumeAdjustments={curve}");
        let values = write_and_read_back(
            dir.path(),
            &mac,
            &[write_curve.as_str()],
            &["volumeAdjustments"],
        );
        assert_eq!(
            values[0]["value"], curve_json,
            "the A3951 confirms its curve"
        );
        save_and_apply_custom_profile(dir.path(), &mac);
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "resetButtonsToDefault=true",
            ],
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "the A3951 reset failed: {stdout}");
        assert!(
            stdout.contains("resetButtonsToDefault: accepted (acknowledged)"),
            "{stdout}"
        );
    }

    /// The batch-five single-with-peers families confirm their ambient mode, the mode-cycle flags, the double-press
    /// action, the high-volume limiter, the multipoint and prompt flags, LDAC and the power-off delay through the
    /// device commands. The Space One Pro's own battery notice and the Space Q45's low-battery prompt are confirmed
    /// in their own tests, and the packed manual levels stay out of the catalog, so those cells stay open.
    #[test]
    fn the_single_with_peers_batch_five_families_confirm_their_mode_controls() {
        let dir = tempdir().expect("temporary directory");
        let curve = "10,-20,30,-40,50,-60,70,-80";
        let curve_json =
            serde_json::json!({"type": "i16Vec", "value": [10, -20, 30, -40, 50, -60, 70, -80]});

        // The A3035: the single battery, the ambient mode, the cycle flags and the Space One family controls.
        let mac = add_demo(dir.path(), A3035);
        let settings = list_settings(dir.path(), &mac, &[]);
        let mut ids = setting_ids(&settings);
        ids.sort_unstable();
        let mut wanted = vec![
            "ambientSoundMode",
            "autoPowerOff",
            "batteryLevel",
            "customEqualizerProfile",
            "presetEqualizerProfile",
            "doublePress",
            "dualConnections",
            "exportCustomEqualizerProfiles",
            "exportCustomEqualizerProfilesOutput",
            "firmwareVersion",
            "importCustomEqualizerProfiles",
            "ldac",
            "limitHighVolume",
            "limitHighVolumeDbLimit",
            "limitHighVolumeRefreshRate",
            "noiseCancelingModeInCycle",
            "normalModeInCycle",
            "powerOnBatteryNotice",
            "transparencyModeInCycle",
            "voicePrompt",
            "volumeAdjustments",
            "adaptiveNoiseCanceling",
            "autoPlayPause",
            "manualNoiseCanceling",
            "manualTransparency",
            "noiseCancelingMode",
            "singlePress",
            "windNoiseSuppression",
        ];
        wanted.sort_unstable();
        assert_eq!(
            wanted, ids,
            "the A3035 lists the settings its confirmed state reports"
        );
        for (id, value) in [
            ("batteryLevel", "100%"),
            ("firmwareVersion", "06.87"),
            ("ambientSoundMode", "NoiseCanceling"),
            ("autoPowerOff", "90m"),
            ("limitHighVolumeRefreshRate", "RealTime"),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "string", "value": value}),
                "the A3035 reports its confirmed {id}"
            );
        }
        assert_eq!(
            get_setting_json(dir.path(), &mac, "volumeAdjustments"),
            serde_json::json!({"type": "i16Vec", "value": [0, 0, 0, 0, 0, 0, 0, 0]}),
            "the A3035 reports its confirmed curve"
        );
        for (id, value) in [
            ("normalModeInCycle", false),
            ("transparencyModeInCycle", true),
            ("noiseCancelingModeInCycle", true),
            ("limitHighVolume", false),
            ("dualConnections", false),
            ("voicePrompt", true),
            ("powerOnBatteryNotice", true),
            ("ldac", true),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "bool", "value": value}),
                "the A3035 reads its confirmed {id}"
            );
        }
        assert_eq!(
            get_setting_json(dir.path(), &mac, "doublePress"),
            serde_json::json!({"type": "optionalString", "value": "BassUp"}),
            "the A3035 reads its confirmed double press"
        );
        assert_eq!(
            get_setting_json(dir.path(), &mac, "limitHighVolumeDbLimit"),
            serde_json::json!({"type": "i32", "value": 90}),
            "the A3035 reports its confirmed limiter level"
        );
        let writes = [
            "ambientSoundMode=Transparency",
            "normalModeInCycle=true",
            "transparencyModeInCycle=false",
            "noiseCancelingModeInCycle=false",
            "doublePress=BassUp",
            "limitHighVolume=true",
            "limitHighVolumeDbLimit=85",
            "limitHighVolumeRefreshRate=10s",
            "dualConnections=true",
            "voicePrompt=false",
            "powerOnBatteryNotice=false",
            "ldac=false",
            "autoPowerOff=60m",
        ];
        let expected: Vec<(&str, serde_json::Value)> =
            writes.iter().map(|write| reported_after(write)).collect();
        let reads: Vec<&str> = expected.iter().map(|(id, _)| *id).collect();
        let values = write_and_read_back(dir.path(), &mac, &writes, &reads);
        assert_reported(&values, &expected);
        let write_curve = format!("volumeAdjustments={curve}");
        let values = write_and_read_back(
            dir.path(),
            &mac,
            &[write_curve.as_str()],
            &["volumeAdjustments"],
        );
        assert_eq!(
            values[0]["value"], curve_json,
            "the A3035 confirms its curve"
        );
        save_and_apply_custom_profile(dir.path(), &mac);

        // The A3062: the same Space One controls with its own battery, firmware, prompt and peer state.
        let mac = add_demo(dir.path(), A3062);
        let settings = list_settings(dir.path(), &mac, &[]);
        let mut ids = setting_ids(&settings);
        ids.sort_unstable();
        let mut wanted = vec![
            "ambientSoundMode",
            "autoPowerOff",
            "batteryLevel",
            "customEqualizerProfile",
            "presetEqualizerProfile",
            "doublePress",
            "dualConnections",
            "exportCustomEqualizerProfiles",
            "exportCustomEqualizerProfilesOutput",
            "firmwareVersion",
            "importCustomEqualizerProfiles",
            "ldac",
            "limitHighVolume",
            "limitHighVolumeDbLimit",
            "limitHighVolumeRefreshRate",
            "lowBatteryPrompt",
            "noiseCancelingModeInCycle",
            "normalModeInCycle",
            "transparencyModeInCycle",
            "voicePrompt",
            "volumeAdjustments",
            "isCharging",
            "adaptiveNoiseCanceling",
            "dolbyAudio",
            "manualNoiseCanceling",
            "manualTransparency",
            "noiseCancelingMode",
            "sideTone",
            "singlePress",
            "windNoiseSuppression",
        ];
        wanted.sort_unstable();
        assert_eq!(
            wanted, ids,
            "the A3062 lists the settings its confirmed state reports"
        );
        for (id, value) in [
            ("batteryLevel", "30%"),
            ("firmwareVersion", "04.39"),
            ("ambientSoundMode", "Normal"),
            ("autoPowerOff", "60m"),
            ("limitHighVolumeRefreshRate", "RealTime"),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "string", "value": value}),
                "the A3062 reports its confirmed {id}"
            );
        }
        assert_eq!(
            get_setting_json(dir.path(), &mac, "volumeAdjustments"),
            serde_json::json!({"type": "i16Vec", "value": [0, 0, 0, 0, 0, 0, 0, 0]}),
            "the A3062 reports its confirmed curve"
        );
        for (id, value) in [
            ("normalModeInCycle", false),
            ("transparencyModeInCycle", true),
            ("noiseCancelingModeInCycle", true),
            ("limitHighVolume", false),
            ("dualConnections", true),
            ("voicePrompt", true),
            ("lowBatteryPrompt", true),
            ("ldac", false),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "bool", "value": value}),
                "the A3062 reads its confirmed {id}"
            );
        }
        assert_eq!(
            get_setting_json(dir.path(), &mac, "doublePress"),
            serde_json::json!({"type": "optionalString", "value": null}),
            "the A3062 lists its confirmed double press"
        );
        assert_eq!(
            get_setting_json(dir.path(), &mac, "limitHighVolumeDbLimit"),
            serde_json::json!({"type": "i32", "value": 90}),
            "the A3062 reports its confirmed limiter level"
        );
        let writes = [
            "ambientSoundMode=NoiseCanceling",
            "normalModeInCycle=true",
            "transparencyModeInCycle=false",
            "noiseCancelingModeInCycle=false",
            "doublePress=BassUp",
            "limitHighVolume=true",
            "limitHighVolumeDbLimit=85",
            "limitHighVolumeRefreshRate=10s",
            "dualConnections=false",
            "voicePrompt=false",
            "lowBatteryPrompt=false",
            "ldac=true",
            "autoPowerOff=60m",
        ];
        let expected: Vec<(&str, serde_json::Value)> =
            writes.iter().map(|write| reported_after(write)).collect();
        let reads: Vec<&str> = expected.iter().map(|(id, _)| *id).collect();
        let values = write_and_read_back(dir.path(), &mac, &writes, &reads);
        assert_reported(&values, &expected);
        let values = write_and_read_back(
            dir.path(),
            &mac,
            &[write_curve.as_str()],
            &["volumeAdjustments"],
        );
        assert_eq!(
            values[0]["value"], curve_json,
            "the A3062 confirms its curve"
        );
        save_and_apply_custom_profile(dir.path(), &mac);
    }

    /// The batch-six dual-state DRC families list and read their own confirmed state: both per-earbud batteries and
    /// the charging case, the firmware pair, the TWS status, the ambient mode and its noise-canceling and
    /// transparency sub-modes, the mode-cycle flags, the six button actions, the touch tone, the gaming mode, the
    /// wearing detection and the user curve. Their virtual responders do not apply the mode-cycle or
    /// wearing-detection writes, so those four rows stay confirmed reads; every other writable row is written and
    /// confirmed by a fresh read.
    fn check_dual_state_drc_batch_six_family(dir: &Path, model: &str) {
        let mac = add_demo(dir, model);
        let settings = list_settings(dir, &mac, &[]);
        let mut ids = setting_ids(&settings);
        ids.sort_unstable();
        let mut wanted = vec![
            "ambientSoundMode",
            "batteryLevelLeft",
            "batteryLevelRight",
            "caseBatteryLevel",
            "customEqualizerProfile",
            "presetEqualizerProfile",
            "exportCustomEqualizerProfiles",
            "exportCustomEqualizerProfilesOutput",
            "firmwareVersionLeft",
            "firmwareVersionRight",
            "gamingMode",
            "importCustomEqualizerProfiles",
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "noiseCancelingMode",
            "noiseCancelingModeInCycle",
            "normalModeInCycle",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
            "touchTone",
            "transparencyMode",
            "transparencyModeInCycle",
            "twsStatus",
            "volumeAdjustments",
            "wearingDetection",
            "hostDevice",
            "isChargingLeft",
            "isChargingRight",
        ];
        wanted.sort_unstable();
        assert_eq!(
            wanted, ids,
            "the {model} lists the settings its confirmed state reports"
        );
        for (id, value) in [
            ("ambientSoundMode", "NoiseCanceling"),
            ("batteryLevelLeft", "0%"),
            ("batteryLevelRight", "0%"),
            ("caseBatteryLevel", "0%"),
            ("firmwareVersionLeft", "00.00"),
            ("firmwareVersionRight", "00.00"),
            ("noiseCancelingMode", "Transport"),
            ("transparencyMode", "VocalMode"),
            ("twsStatus", "Connected"),
        ] {
            assert_eq!(
                get_setting_json(dir, &mac, id),
                serde_json::json!({"type": "string", "value": value}),
                "the {model} reports its confirmed {id}"
            );
        }
        for (id, value) in [
            ("gamingMode", false),
            ("normalModeInCycle", true),
            ("transparencyModeInCycle", true),
            ("noiseCancelingModeInCycle", true),
            ("wearingDetection", false),
            ("touchTone", false),
        ] {
            assert_eq!(
                get_setting_json(dir, &mac, id),
                serde_json::json!({"type": "bool", "value": value}),
                "the {model} reads its confirmed {id}"
            );
        }
        for id in [
            "leftSinglePress",
            "rightSinglePress",
            "leftDoublePress",
            "rightDoublePress",
            "leftLongPress",
            "rightLongPress",
        ] {
            assert_eq!(
                get_setting_json(dir, &mac, id),
                serde_json::json!({"type": "optionalString", "value": "VolumeUp"}),
                "the {model} reads its confirmed {id}"
            );
        }
        assert_eq!(
            get_setting_json(dir, &mac, "volumeAdjustments"),
            serde_json::json!({"type": "i16Vec", "value": [0, 0, 0, 0, 0, 0, 0, 0]}),
            "the {model} reports its confirmed curve"
        );
        let writes = [
            "ambientSoundMode=Transparency",
            "noiseCancelingMode=Indoor",
            "transparencyMode=FullyTransparent",
            "gamingMode=true",
            "touchTone=true",
            "leftSinglePress=VolumeDown",
            "rightSinglePress=VolumeDown",
            "leftDoublePress=VolumeDown",
            "rightDoublePress=VolumeDown",
            "leftLongPress=VolumeDown",
            "rightLongPress=VolumeDown",
        ];
        let mut expected: Vec<(&str, serde_json::Value)> =
            writes.iter().map(|write| reported_after(write)).collect();
        // The mode-cycle rows and the wearing detection are exposed and readable; their virtual responders do not
        // apply the write, so the reads below are the confirmed values, not a write claim.
        expected.extend([
            (
                "normalModeInCycle",
                serde_json::json!({"type": "bool", "value": true}),
            ),
            (
                "transparencyModeInCycle",
                serde_json::json!({"type": "bool", "value": true}),
            ),
            (
                "noiseCancelingModeInCycle",
                serde_json::json!({"type": "bool", "value": true}),
            ),
            (
                "wearingDetection",
                serde_json::json!({"type": "bool", "value": false}),
            ),
        ]);
        let reads: Vec<&str> = expected.iter().map(|(id, _)| *id).collect();
        let values = write_and_read_back(dir, &mac, &writes, &reads);
        assert_reported(&values, &expected);
        let write_curve = "volumeAdjustments=10,-20,30,-40,50,-60,70,-80";
        let values = write_and_read_back(dir, &mac, &[write_curve], &["volumeAdjustments"]);
        assert_eq!(
            values[0]["value"],
            serde_json::json!({"type": "i16Vec", "value": [10, -20, 30, -40, 50, -60, 70, -80]}),
            "the {model} confirms its curve"
        );
        save_and_apply_custom_profile(dir, &mac);
        let output = run(
            dir,
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "resetButtonsToDefault=true",
            ],
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "the {model} reset failed: {stdout}"
        );
        assert!(
            stdout.contains("resetButtonsToDefault: accepted (acknowledged)"),
            "{stdout}"
        );
    }

    #[test]
    fn the_dual_state_drc_batch_six_families_read_and_control_their_confirmed_state() {
        let dir = tempdir().expect("temporary directory");
        check_dual_state_drc_batch_six_family(dir.path(), A3933);
        check_dual_state_drc_batch_six_family(dir.path(), A3939);
    }

    /// The batch-six Liberty 4 lists and reads its own confirmed state and writes its controls: both batteries and
    /// the charging case, the firmware pair, the TWS status, the ambient mode and wind suppression, the three
    /// mode-cycle flags, the six press actions, the spatial-audio enable and its two modes, the wear, prompt, LDAC
    /// and power rows, the press sensitivity, multipoint, the user curve and a saved profile.
    #[test]
    fn the_dual_with_peers_batch_six_liberty_four_controls_its_confirmed_state() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3953);
        let settings = list_settings(dir.path(), &mac, &[]);
        let mut ids = setting_ids(&settings);
        ids.sort_unstable();
        let mut wanted = vec![
            "ambientSoundMode",
            "ambientSoundPrompt",
            "autoPowerOff",
            "batteryLevelLeft",
            "batteryLevelRight",
            "caseBatteryLevel",
            "customEqualizerProfile",
            "presetEqualizerProfile",
            "dualConnections",
            "exportCustomEqualizerProfiles",
            "exportCustomEqualizerProfilesOutput",
            "firmwareVersionLeft",
            "firmwareVersionRight",
            "importCustomEqualizerProfiles",
            "ldac",
            "leftDoublePress",
            "leftSinglePress",
            "leftTriplePress",
            "lowBatteryPrompt",
            "noiseCancelingModeInCycle",
            "normalModeInCycle",
            "pressSensitivity",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightSinglePress",
            "rightTriplePress",
            "spatialAudio",
            "spatialAudioMode",
            "spatialAudioMusicMode",
            "transparencyModeInCycle",
            "twsStatus",
            "volumeAdjustments",
            "wearingDetection",
            "wearingTone",
            "windNoiseSuppression",
            "hostDevice",
            "isChargingLeft",
            "isChargingRight",
        ];
        wanted.sort_unstable();
        assert_eq!(
            wanted, ids,
            "the Liberty 4 lists the settings its confirmed state reports"
        );
        for (id, value) in [
            ("ambientSoundMode", "Normal"),
            ("autoPowerOff", "30m"),
            ("batteryLevelLeft", "100%"),
            ("batteryLevelRight", "100%"),
            ("caseBatteryLevel", "100%"),
            ("firmwareVersionLeft", "03.23"),
            ("firmwareVersionRight", "03.23"),
            ("spatialAudioMode", "Music"),
            ("spatialAudioMusicMode", "Fixed"),
            ("twsStatus", "Connected"),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "string", "value": value}),
                "the Liberty 4 reports its confirmed {id}"
            );
        }
        for (id, value) in [
            ("ambientSoundPrompt", true),
            ("dualConnections", false),
            ("ldac", false),
            ("lowBatteryPrompt", true),
            ("noiseCancelingModeInCycle", true),
            ("normalModeInCycle", false),
            ("spatialAudio", false),
            ("transparencyModeInCycle", true),
            ("wearingDetection", true),
            ("wearingTone", true),
            ("windNoiseSuppression", true),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "bool", "value": value}),
                "the Liberty 4 reads its confirmed {id}"
            );
        }
        for (id, value) in [
            ("leftSinglePress", Some("PlayPause")),
            ("rightSinglePress", Some("PlayPause")),
            ("leftDoublePress", Some("AmbientSoundMode")),
            ("rightDoublePress", Some("AmbientSoundMode")),
            ("leftTriplePress", Some("PreviousSong")),
            ("rightTriplePress", Some("NextSong")),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "optionalString", "value": value}),
                "the Liberty 4 reads its confirmed {id}"
            );
        }
        assert_eq!(
            get_setting_json(dir.path(), &mac, "pressSensitivity"),
            serde_json::json!({"type": "i32", "value": 0}),
            "the Liberty 4 reports its confirmed press sensitivity"
        );
        assert_eq!(
            get_setting_json(dir.path(), &mac, "volumeAdjustments"),
            serde_json::json!({"type": "i16Vec", "value": [0, 0, 0, 0, 0, 0, 0, 0]}),
            "the Liberty 4 reports its confirmed curve"
        );
        let writes = [
            "ambientSoundMode=NoiseCanceling",
            "windNoiseSuppression=false",
            "normalModeInCycle=true",
            "transparencyModeInCycle=false",
            "noiseCancelingModeInCycle=false",
            "spatialAudio=true",
            "spatialAudioMode=Movie",
            "spatialAudioMusicMode=HeadTracking",
            "leftSinglePress=VolumeDown",
            "rightSinglePress=VolumeDown",
            "leftDoublePress=VolumeDown",
            "rightDoublePress=VolumeDown",
            "leftTriplePress=VolumeDown",
            "rightTriplePress=VolumeDown",
            "dualConnections=true",
            "wearingDetection=false",
            "wearingTone=false",
            "ambientSoundPrompt=false",
            "lowBatteryPrompt=false",
            "ldac=true",
            "pressSensitivity=2",
            "autoPowerOff=60m",
        ];
        let expected: Vec<(&str, serde_json::Value)> =
            writes.iter().map(|write| reported_after(write)).collect();
        let reads: Vec<&str> = expected.iter().map(|(id, _)| *id).collect();
        let values = write_and_read_back(dir.path(), &mac, &writes, &reads);
        assert_reported(&values, &expected);
        let write_curve = "volumeAdjustments=10,-20,30,-40,50,-60,70,-80";
        let values = write_and_read_back(dir.path(), &mac, &[write_curve], &["volumeAdjustments"]);
        assert_eq!(
            values[0]["value"],
            serde_json::json!({"type": "i16Vec", "value": [10, -20, 30, -40, 50, -60, 70, -80]}),
            "the Liberty 4 confirms its curve"
        );
        save_and_apply_custom_profile(dir.path(), &mac);
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "resetButtonsToDefault=true",
            ],
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "the Liberty 4 reset failed: {stdout}"
        );
        assert!(
            stdout.contains("resetButtonsToDefault: accepted (acknowledged)"),
            "{stdout}"
        );
    }

    /// The batch-six Space A40 lists and reads its own confirmed state: both batteries and the charging case, the
    /// firmware pair, the TWS status, the ambient mode and its noise-canceling/transparency sub-modes, the manual
    /// noise-canceling level and wind suppression, the three mode-cycle flags, the six press actions, the touch tone,
    /// the gaming mode, LDAC, multipoint, the power-off delay, the user curve and a saved profile. Its virtual
    /// responder does not apply the mode-cycle or equalizer writes, so those rows stay confirmed reads.
    #[test]
    fn the_space_a40_batch_six_family_reads_its_confirmed_state() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3936);
        let settings = list_settings(dir.path(), &mac, &[]);
        let mut ids = setting_ids(&settings);
        ids.sort_unstable();
        let mut wanted = vec![
            "adaptiveNoiseCanceling",
            "ambientSoundMode",
            "autoPowerOff",
            "batteryLevelLeft",
            "batteryLevelRight",
            "caseBatteryLevel",
            "customEqualizerProfile",
            "presetEqualizerProfile",
            "dualConnections",
            "exportCustomEqualizerProfiles",
            "exportCustomEqualizerProfilesOutput",
            "firmwareVersionLeft",
            "firmwareVersionRight",
            "gamingMode",
            "importCustomEqualizerProfiles",
            "ldac",
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "manualNoiseCanceling",
            "noiseCancelingMode",
            "noiseCancelingModeInCycle",
            "normalModeInCycle",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
            "touchTone",
            "transparencyMode",
            "transparencyModeInCycle",
            "twsStatus",
            "volumeAdjustments",
            "windNoiseDetected",
            "windNoiseSuppression",
            "hostDevice",
            "isChargingLeft",
            "isChargingRight",
        ];
        wanted.sort_unstable();
        assert_eq!(
            wanted, ids,
            "the Space A40 lists the settings its confirmed state reports"
        );
        for (id, value) in [
            ("adaptiveNoiseCanceling", "LowNoise"),
            ("ambientSoundMode", "Normal"),
            ("autoPowerOff", "30m"),
            ("batteryLevelLeft", "100%"),
            ("batteryLevelRight", "60%"),
            ("caseBatteryLevel", "80%"),
            ("firmwareVersionLeft", "04.19"),
            ("firmwareVersionRight", "04.19"),
            ("manualNoiseCanceling", "Strong"),
            ("noiseCancelingMode", "Adaptive"),
            ("transparencyMode", "FullyTransparent"),
            ("twsStatus", "Connected"),
            ("windNoiseDetected", "false"),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "string", "value": value}),
                "the Space A40 reports its confirmed {id}"
            );
        }
        for (id, value) in [
            ("dualConnections", true),
            ("gamingMode", false),
            ("ldac", false),
            ("noiseCancelingModeInCycle", true),
            ("normalModeInCycle", true),
            ("touchTone", false),
            ("transparencyModeInCycle", true),
            ("windNoiseSuppression", false),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "bool", "value": value}),
                "the Space A40 reads its confirmed {id}"
            );
        }
        for (id, value) in [
            ("leftSinglePress", serde_json::Value::Null),
            ("rightSinglePress", serde_json::Value::Null),
            ("leftDoublePress", serde_json::json!("NextSong")),
            ("rightDoublePress", serde_json::json!("PlayPause")),
            ("leftLongPress", serde_json::json!("AmbientSoundMode")),
            ("rightLongPress", serde_json::json!("GamingMode")),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "optionalString", "value": value}),
                "the Space A40 reads its confirmed {id}"
            );
        }
        assert_eq!(
            get_setting_json(dir.path(), &mac, "volumeAdjustments"),
            serde_json::json!({"type": "i16Vec", "value": [0, 0, 0, 0, 0, 0, 0, 0]}),
            "the Space A40 reports its confirmed curve"
        );
        let writes = [
            "noiseCancelingMode=Manual",
            "transparencyMode=VocalMode",
            "manualNoiseCanceling=Weak",
            "windNoiseSuppression=true",
            "gamingMode=true",
            "touchTone=true",
            "ldac=true",
            "dualConnections=false",
            "autoPowerOff=60m",
            "leftSinglePress=VolumeUp",
            "rightSinglePress=VolumeUp",
            "leftDoublePress=VolumeUp",
            "rightDoublePress=VolumeUp",
            "leftLongPress=VolumeUp",
            "rightLongPress=VolumeUp",
        ];
        let mut expected: Vec<(&str, serde_json::Value)> =
            writes.iter().map(|write| reported_after(write)).collect();
        // The mode-cycle rows are exposed and readable; the responder does not apply their write, so the reads are
        // the confirmed values, not a write claim.
        expected.extend([
            (
                "normalModeInCycle",
                serde_json::json!({"type": "bool", "value": true}),
            ),
            (
                "transparencyModeInCycle",
                serde_json::json!({"type": "bool", "value": true}),
            ),
            (
                "noiseCancelingModeInCycle",
                serde_json::json!({"type": "bool", "value": true}),
            ),
            (
                "volumeAdjustments",
                serde_json::json!({"type": "i16Vec", "value": [0, 0, 0, 0, 0, 0, 0, 0]}),
            ),
        ]);
        let reads: Vec<&str> = expected.iter().map(|(id, _)| *id).collect();
        let values = write_and_read_back(dir.path(), &mac, &writes, &reads);
        assert_reported(&values, &expected);
        save_custom_profile(dir.path(), &mac);
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "resetButtonsToDefault=true",
            ],
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "the Space A40 reset failed: {stdout}"
        );
        assert!(
            stdout.contains("resetButtonsToDefault: accepted (acknowledged)"),
            "{stdout}"
        );
    }

    /// The batch-six Sport X20 lists and reads its own confirmed state: both batteries and the charging case, the
    /// firmware pair, the TWS status, the ambient mode and its noise-canceling/transparency sub-modes, the manual
    /// noise-canceling level and wind suppression, the three mode-cycle flags, the six press actions, the touch tone,
    /// multipoint, surround sound, the power-off delay, the user curve and a saved profile. Its virtual responder does
    /// not apply the mode-cycle or equalizer writes and the model has no reset action, so those rows stay confirmed
    /// reads.
    #[test]
    fn the_sport_x20_batch_six_family_reads_its_confirmed_state() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3968);
        let settings = list_settings(dir.path(), &mac, &[]);
        let mut ids = setting_ids(&settings);
        ids.sort_unstable();
        let mut wanted = vec![
            "adaptiveNoiseCanceling",
            "ambientSoundMode",
            "autoPowerOff",
            "batteryLevelLeft",
            "batteryLevelRight",
            "caseBatteryLevel",
            "customEqualizerProfile",
            "presetEqualizerProfile",
            "dualConnections",
            "exportCustomEqualizerProfiles",
            "exportCustomEqualizerProfilesOutput",
            "firmwareVersionLeft",
            "firmwareVersionRight",
            "importCustomEqualizerProfiles",
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "manualNoiseCanceling",
            "noiseCancelingMode",
            "noiseCancelingModeInCycle",
            "normalModeInCycle",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
            "surroundSound",
            "touchTone",
            "transparencyMode",
            "transparencyModeInCycle",
            "twsStatus",
            "volumeAdjustments",
            "windNoiseDetected",
            "windNoiseSuppression",
            "hostDevice",
            "isChargingLeft",
            "isChargingRight",
        ];
        wanted.sort_unstable();
        assert_eq!(
            wanted, ids,
            "the Sport X20 lists the settings its confirmed state reports"
        );
        for (id, value) in [
            ("adaptiveNoiseCanceling", "HighNoise"),
            ("ambientSoundMode", "NoiseCanceling"),
            ("autoPowerOff", "30m"),
            ("batteryLevelLeft", "100%"),
            ("batteryLevelRight", "100%"),
            ("caseBatteryLevel", "40%"),
            ("firmwareVersionLeft", "01.65"),
            ("firmwareVersionRight", "01.65"),
            ("manualNoiseCanceling", "Strong"),
            ("noiseCancelingMode", "Manual"),
            ("transparencyMode", "VocalMode"),
            ("twsStatus", "Connected"),
            ("windNoiseDetected", "false"),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "string", "value": value}),
                "the Sport X20 reports its confirmed {id}"
            );
        }
        for (id, value) in [
            ("dualConnections", true),
            ("noiseCancelingModeInCycle", true),
            ("normalModeInCycle", true),
            ("surroundSound", true),
            ("touchTone", false),
            ("transparencyModeInCycle", true),
            ("windNoiseSuppression", false),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "bool", "value": value}),
                "the Sport X20 reads its confirmed {id}"
            );
        }
        for (id, value) in [
            ("leftSinglePress", Some("VolumeDown")),
            ("rightSinglePress", Some("PlayPause")),
            ("leftDoublePress", Some("VolumeUp")),
            ("rightDoublePress", Some("NextSong")),
            ("leftLongPress", Some("AmbientSoundMode")),
            ("rightLongPress", Some("AmbientSoundMode")),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "optionalString", "value": value}),
                "the Sport X20 reads its confirmed {id}"
            );
        }
        assert_eq!(
            get_setting_json(dir.path(), &mac, "volumeAdjustments"),
            serde_json::json!({"type": "i16Vec", "value": [0, 0, 0, 0, 0, 0, 0, 0]}),
            "the Sport X20 reports its confirmed curve"
        );
        let writes = [
            "noiseCancelingMode=Adaptive",
            "transparencyMode=FullyTransparent",
            "manualNoiseCanceling=Weak",
            "windNoiseSuppression=true",
            "touchTone=true",
            "surroundSound=false",
            "dualConnections=false",
            "autoPowerOff=60m",
            "leftSinglePress=VolumeUp",
            "rightSinglePress=VolumeUp",
            "leftDoublePress=VolumeUp",
            "rightDoublePress=VolumeUp",
            "leftLongPress=VolumeUp",
            "rightLongPress=VolumeUp",
        ];
        let mut expected: Vec<(&str, serde_json::Value)> =
            writes.iter().map(|write| reported_after(write)).collect();
        // The mode-cycle rows and the curve are exposed and readable; the responder does not apply their write, so
        // the reads are the confirmed values, not a write claim.
        expected.extend([
            (
                "normalModeInCycle",
                serde_json::json!({"type": "bool", "value": true}),
            ),
            (
                "transparencyModeInCycle",
                serde_json::json!({"type": "bool", "value": true}),
            ),
            (
                "noiseCancelingModeInCycle",
                serde_json::json!({"type": "bool", "value": true}),
            ),
            (
                "volumeAdjustments",
                serde_json::json!({"type": "i16Vec", "value": [0, 0, 0, 0, 0, 0, 0, 0]}),
            ),
        ]);
        let reads: Vec<&str> = expected.iter().map(|(id, _)| *id).collect();
        let values = write_and_read_back(dir.path(), &mac, &writes, &reads);
        assert_reported(&values, &expected);
        save_custom_profile(dir.path(), &mac);
    }

    /// The batch-six P30i lists and reads its own confirmed state: both per-earbud batteries, the firmware pair, the
    /// TWS status, the ambient mode, the adaptive/multi-scene noise-canceling reads and the manual level, the wind
    /// detection and suppression, the three mode-cycle flags, the eight press actions, the touch tone, the gaming
    /// mode, multipoint, surround sound, the power-off delay, the user curve and a saved profile. Its virtual
    /// responder does not apply the button-action writes, so the eight gestures stay confirmed reads.
    #[test]
    fn the_p30i_batch_six_family_controls_its_confirmed_state() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3959);
        let settings = list_settings(dir.path(), &mac, &[]);
        let mut ids = setting_ids(&settings);
        ids.sort_unstable();
        let mut wanted = vec![
            "adaptiveNoiseCanceling",
            "adaptiveNoiseCancelingSensitivityLevel",
            "ambientSoundMode",
            "autoPowerOff",
            "batteryLevelLeft",
            "batteryLevelRight",
            "customEqualizerProfile",
            "presetEqualizerProfile",
            "dualConnections",
            "exportCustomEqualizerProfiles",
            "exportCustomEqualizerProfilesOutput",
            "firmwareVersionLeft",
            "firmwareVersionRight",
            "gamingMode",
            "importCustomEqualizerProfiles",
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "leftTriplePress",
            "lowBatteryPrompt",
            "manualNoiseCanceling",
            "multiSceneNoiseCanceling",
            "noiseCancelingMode",
            "noiseCancelingModeInCycle",
            "normalModeInCycle",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
            "rightTriplePress",
            "surroundSound",
            "touchTone",
            "transparencyModeInCycle",
            "twsStatus",
            "volumeAdjustments",
            "windNoiseDetected",
            "windNoiseSuppression",
            "hostDevice",
            "isChargingLeft",
            "isChargingRight",
        ];
        wanted.sort_unstable();
        assert_eq!(
            wanted, ids,
            "the P30i lists the settings its confirmed state reports"
        );
        for (id, value) in [
            ("adaptiveNoiseCanceling", "5/5"),
            ("ambientSoundMode", "NoiseCanceling"),
            ("autoPowerOff", "10m"),
            ("batteryLevelLeft", "50%"),
            ("batteryLevelRight", "60%"),
            ("firmwareVersionLeft", "01.64"),
            ("firmwareVersionRight", "01.64"),
            ("multiSceneNoiseCanceling", "Outdoor"),
            ("noiseCancelingMode", "Manual"),
            ("twsStatus", "Connected"),
            ("windNoiseDetected", "false"),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "string", "value": value}),
                "the P30i reports its confirmed {id}"
            );
        }
        for (id, value) in [
            ("adaptiveNoiseCancelingSensitivityLevel", 255),
            ("manualNoiseCanceling", 5),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "i32", "value": value}),
                "the P30i reports its confirmed {id}"
            );
        }
        for (id, value) in [
            ("dualConnections", true),
            ("gamingMode", false),
            ("lowBatteryPrompt", true),
            ("noiseCancelingModeInCycle", true),
            ("normalModeInCycle", false),
            ("surroundSound", false),
            ("touchTone", true),
            ("transparencyModeInCycle", true),
            ("windNoiseSuppression", true),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "bool", "value": value}),
                "the P30i reads its confirmed {id}"
            );
        }
        for (id, value) in [
            ("leftSinglePress", Some("VolumeDown")),
            ("rightSinglePress", Some("VolumeUp")),
            ("leftDoublePress", Some("PlayPause")),
            ("rightDoublePress", Some("PlayPause")),
            ("leftTriplePress", Some("PreviousSong")),
            ("rightTriplePress", Some("NextSong")),
            ("leftLongPress", Some("AmbientSoundMode")),
            ("rightLongPress", Some("AmbientSoundMode")),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "optionalString", "value": value}),
                "the P30i reads its confirmed {id}"
            );
        }
        assert_eq!(
            get_setting_json(dir.path(), &mac, "volumeAdjustments"),
            serde_json::json!({"type": "i16Vec", "value": [-19, 0, 41, 51, 51, 32, 24, 59]}),
            "the P30i reports its confirmed curve"
        );
        let writes = [
            "ambientSoundMode=Transparency",
            "noiseCancelingMode=Adaptive",
            "manualNoiseCanceling=3",
            "windNoiseSuppression=false",
            "multiSceneNoiseCanceling=Transport",
            "gamingMode=true",
            "normalModeInCycle=true",
            "transparencyModeInCycle=false",
            "noiseCancelingModeInCycle=false",
            "dualConnections=false",
            "touchTone=false",
            "lowBatteryPrompt=false",
            "surroundSound=true",
            "autoPowerOff=disabled",
        ];
        let expected: Vec<(&str, serde_json::Value)> =
            writes.iter().map(|write| reported_after(write)).collect();
        let reads: Vec<&str> = expected.iter().map(|(id, _)| *id).collect();
        let values = write_and_read_back(dir.path(), &mac, &writes, &reads);
        assert_reported(&values, &expected);
        let write_curve = "volumeAdjustments=10,-20,30,-40,50,-60,70,-80";
        let values = write_and_read_back(dir.path(), &mac, &[write_curve], &["volumeAdjustments"]);
        assert_eq!(
            values[0]["value"],
            serde_json::json!({"type": "i16Vec", "value": [10, -20, 30, -40, 50, -60, 70, -80]}),
            "the P30i confirms its curve"
        );
        save_and_apply_custom_profile(dir.path(), &mac);
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "resetButtonsToDefault=true",
            ],
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "the P30i reset failed: {stdout}");
        assert!(
            stdout.contains("resetButtonsToDefault: accepted (acknowledged)"),
            "{stdout}"
        );
    }

    /// The batch-seven Liberty 3 Pro lists and reads its own confirmed state: both earbud batteries, the charging
    /// case, the firmware pair, the TWS status, the ambient mode with its adaptive and manual noise-canceling and
    /// transparency sub-modes, the wind suppression, the mode-cycle flags, the six press actions, LDAC, the touch,
    /// wear and tone rows and the user curve. Its virtual responder does not apply the mode-cycle or equalizer
    /// writes, so those rows stay confirmed reads; every other writable row is written and confirmed by a fresh
    /// read.
    #[test]
    fn the_dual_state_liberty_three_pro_batch_seven_controls_its_confirmed_state() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3952);
        let settings = list_settings(dir.path(), &mac, &[]);
        let mut ids = setting_ids(&settings);
        ids.sort_unstable();
        let mut wanted = vec![
            "adaptiveNoiseCanceling",
            "ambientSoundMode",
            "autoPowerOff",
            "batteryLevelLeft",
            "batteryLevelRight",
            "caseBatteryLevel",
            "customEqualizerProfile",
            "presetEqualizerProfile",
            "exportCustomEqualizerProfiles",
            "exportCustomEqualizerProfilesOutput",
            "firmwareVersionLeft",
            "firmwareVersionRight",
            "importCustomEqualizerProfiles",
            "ldac",
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "manualNoiseCanceling",
            "noiseCancelingMode",
            "noiseCancelingModeInCycle",
            "normalModeInCycle",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
            "touchTone",
            "transparencyMode",
            "transparencyModeInCycle",
            "twsStatus",
            "volumeAdjustments",
            "wearingDetection",
            "wearingTone",
            "windNoiseSuppression",
            "hostDevice",
            "isChargingLeft",
            "isChargingRight",
        ];
        wanted.sort_unstable();
        assert_eq!(
            wanted, ids,
            "the Liberty 3 Pro lists the settings its confirmed state reports"
        );
        for (id, value) in [
            ("adaptiveNoiseCanceling", "LowNoise"),
            ("ambientSoundMode", "Normal"),
            ("autoPowerOff", "30m"),
            ("batteryLevelLeft", "80%"),
            ("batteryLevelRight", "80%"),
            ("caseBatteryLevel", "80%"),
            ("firmwareVersionLeft", "04.96"),
            ("firmwareVersionRight", "04.96"),
            ("manualNoiseCanceling", "Strong"),
            ("noiseCancelingMode", "Manual"),
            ("transparencyMode", "FullyTransparent"),
            ("twsStatus", "Connected"),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "string", "value": value}),
                "the Liberty 3 Pro reports its confirmed {id}"
            );
        }
        for (id, value) in [
            ("ldac", false),
            ("noiseCancelingModeInCycle", true),
            ("normalModeInCycle", false),
            ("touchTone", true),
            ("transparencyModeInCycle", true),
            ("wearingDetection", true),
            ("wearingTone", false),
            ("windNoiseSuppression", true),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "bool", "value": value}),
                "the Liberty 3 Pro reads its confirmed {id}"
            );
        }
        for (id, value) in [
            ("leftSinglePress", serde_json::Value::Null),
            ("rightSinglePress", serde_json::Value::Null),
            ("leftDoublePress", serde_json::json!("NextSong")),
            ("rightDoublePress", serde_json::json!("PlayPause")),
            ("leftLongPress", serde_json::json!("AmbientSoundMode")),
            ("rightLongPress", serde_json::json!("AmbientSoundMode")),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "optionalString", "value": value}),
                "the Liberty 3 Pro reads its confirmed {id}"
            );
        }
        assert_eq!(
            get_setting_json(dir.path(), &mac, "volumeAdjustments"),
            serde_json::json!({"type": "i16Vec", "value": [-60, -60, -60, -60, -60, -60, -60, -60]}),
            "the Liberty 3 Pro reports its confirmed curve"
        );
        let writes = [
            "ambientSoundMode=NoiseCanceling",
            "transparencyMode=VocalMode",
            "noiseCancelingMode=Adaptive",
            "manualNoiseCanceling=Weak",
            "windNoiseSuppression=false",
            "ldac=true",
            "touchTone=false",
            "wearingDetection=false",
            "wearingTone=true",
            "autoPowerOff=60m",
            "leftSinglePress=VolumeUp",
            "rightSinglePress=VolumeUp",
            "leftDoublePress=VolumeUp",
            "rightDoublePress=VolumeUp",
            "leftLongPress=VolumeUp",
            "rightLongPress=VolumeUp",
        ];
        let expected: Vec<(&str, serde_json::Value)> =
            writes.iter().map(|write| reported_after(write)).collect();
        let reads: Vec<&str> = expected.iter().map(|(id, _)| *id).collect();
        let values = write_and_read_back(dir.path(), &mac, &writes, &reads);
        assert_reported(&values, &expected);
        save_custom_profile(dir.path(), &mac);
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "resetButtonsToDefault=true",
            ],
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "the Liberty 3 Pro reset failed: {stdout}"
        );
        assert!(
            stdout.contains("resetButtonsToDefault: accepted (acknowledged)"),
            "{stdout}"
        );
    }

    /// The batch-seven Liberty 4 NC lists and reads its own confirmed state: both earbud batteries, the charging
    /// case, the firmware pair, the TWS status, the ambient mode with its noise-canceling, transparency,
    /// transportation and environment-detection fields, the wind suppression and its read-only sensor, the three
    /// mode-cycle flags, the six press actions with their triple reads, the limiter, the gaming, leak, surround,
    /// lock, tone and prompt rows, the user curve and a saved profile. Its virtual responder does not apply the
    /// triple-press writes, so those rows stay confirmed reads; every other writable row is written and confirmed
    /// by a fresh read.
    #[test]
    fn the_liberty_four_nc_batch_seven_controls_its_confirmed_state() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3947);
        let settings = list_settings(dir.path(), &mac, &[]);
        let mut ids = setting_ids(&settings);
        ids.sort_unstable();
        let mut wanted = vec![
            "adaptiveNoiseCanceling",
            "ambientSoundMode",
            "autoPowerOff",
            "batteryLevelLeft",
            "batteryLevelRight",
            "caseBatteryLevel",
            "customEqualizerProfile",
            "presetEqualizerProfile",
            "environmentDetection",
            "exportCustomEqualizerProfiles",
            "exportCustomEqualizerProfilesOutput",
            "firmwareVersionLeft",
            "firmwareVersionRight",
            "gamingMode",
            "importCustomEqualizerProfiles",
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "leftTriplePress",
            "limitHighVolume",
            "limitHighVolumeDbLimit",
            "limitHighVolumeRefreshRate",
            "lowBatteryPrompt",
            "manualNoiseCanceling",
            "noiseCancelingMode",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
            "rightTriplePress",
            "soundLeakCompensation",
            "surroundSound",
            "touchLock",
            "touchTone",
            "transparencyMode",
            "transportationMode",
            "twsStatus",
            "volumeAdjustments",
            "wearingTone",
            "windNoiseDetected",
            "windNoiseSuppression",
            "hostDevice",
            "isChargingLeft",
            "isChargingRight",
            "autoPlayPause",
        ];
        wanted.sort_unstable();
        assert_eq!(
            wanted, ids,
            "the Liberty 4 NC lists the settings its confirmed state reports"
        );
        for (id, value) in [
            ("adaptiveNoiseCanceling", "0/5"),
            ("ambientSoundMode", "NoiseCanceling"),
            ("autoPowerOff", "20m"),
            ("batteryLevelLeft", "40%"),
            ("batteryLevelRight", "80%"),
            ("caseBatteryLevel", "40%"),
            ("firmwareVersionLeft", "05.88"),
            ("firmwareVersionRight", "05.88"),
            ("noiseCancelingMode", "Manual"),
            ("transparencyMode", "VocalMode"),
            ("transportationMode", "Car"),
            ("twsStatus", "Connected"),
            ("windNoiseDetected", "false"),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "string", "value": value}),
                "the Liberty 4 NC reports its confirmed {id}"
            );
        }
        for (id, value) in [
            ("environmentDetection", true),
            ("gamingMode", false),
            ("limitHighVolume", true),
            ("lowBatteryPrompt", true),
            ("soundLeakCompensation", true),
            ("surroundSound", false),
            ("touchLock", true),
            ("touchTone", true),
            ("windNoiseSuppression", true),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "bool", "value": value}),
                "the Liberty 4 NC reads its confirmed {id}"
            );
        }
        for (id, value) in [("limitHighVolumeDbLimit", 80), ("manualNoiseCanceling", 5)] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "i32", "value": value}),
                "the Liberty 4 NC reports its confirmed {id}"
            );
        }
        for (id, value) in [
            ("leftSinglePress", serde_json::json!("PlayPause")),
            ("rightSinglePress", serde_json::json!("VoiceAssistant")),
            ("leftDoublePress", serde_json::json!("PreviousSong")),
            ("rightDoublePress", serde_json::json!("NextSong")),
            ("leftLongPress", serde_json::json!("AmbientSoundMode")),
            ("rightLongPress", serde_json::json!("AmbientSoundMode")),
            ("leftTriplePress", serde_json::Value::Null),
            ("rightTriplePress", serde_json::Value::Null),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "optionalString", "value": value}),
                "the Liberty 4 NC reads its confirmed {id}"
            );
        }
        assert_eq!(
            get_setting_json(dir.path(), &mac, "limitHighVolumeRefreshRate"),
            serde_json::json!({"type": "string", "value": "10s"}),
            "the Liberty 4 NC reports its confirmed refresh rate"
        );
        assert_eq!(
            get_setting_json(dir.path(), &mac, "volumeAdjustments"),
            serde_json::json!({"type": "i16Vec", "value": [0, 0, 0, 0, 0, 0, 0, 0]}),
            "the Liberty 4 NC reports its confirmed curve"
        );
        let writes = [
            "ambientSoundMode=Transparency",
            "transparencyMode=FullyTransparent",
            "noiseCancelingMode=Transportation",
            "transportationMode=Train",
            "manualNoiseCanceling=3",
            "windNoiseSuppression=false",
            "environmentDetection=false",
            "gamingMode=true",
            "soundLeakCompensation=false",
            "surroundSound=true",
            "touchLock=false",
            "wearingTone=true",
            "lowBatteryPrompt=false",
            "touchTone=false",
            "limitHighVolume=true",
            "limitHighVolumeDbLimit=85",
            "limitHighVolumeRefreshRate=1m",
            "autoPowerOff=60m",
        ];
        let expected: Vec<(&str, serde_json::Value)> =
            writes.iter().map(|write| reported_after(write)).collect();
        let reads: Vec<&str> = expected.iter().map(|(id, _)| *id).collect();
        let values = write_and_read_back(dir.path(), &mac, &writes, &reads);
        assert_reported(&values, &expected);
        // The eight press actions stay confirmed reads: the virtual responder does not apply their writes, so the
        // catalog and the read-back are the proof that this surface exposes them.
        let write_curve = "volumeAdjustments=10,-20,30,-40,50,-60,70,-80";
        let values = write_and_read_back(dir.path(), &mac, &[write_curve], &["volumeAdjustments"]);
        assert_eq!(
            values[0]["value"],
            serde_json::json!({"type": "i16Vec", "value": [10, -20, 30, -40, 50, -60, 70, -80]}),
            "the Liberty 4 NC confirms its curve"
        );
        save_and_apply_custom_profile(dir.path(), &mac);
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "resetButtonsToDefault=true",
            ],
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "the Liberty 4 NC reset failed: {stdout}"
        );
        assert!(
            stdout.contains("resetButtonsToDefault: accepted (acknowledged)"),
            "{stdout}"
        );
    }

    /// The batch-seven P40i lists and reads its own confirmed state: both earbud batteries, the charging case, the
    /// firmware pair, the TWS status, the ambient mode with its noise-canceling, transparency, manual and
    /// multi-scene fields, the wind suppression and its read-only sensor, the ear-canal personalization, the three
    /// mode-cycle flags, the eight press actions, the limiter, multipoint, the touch and prompt rows, the user curve
    /// and a saved profile. Its virtual responder does not confirm the press-action writes, so those rows stay
    /// confirmed reads; the sound-mode, cycle, limiter, multipoint and power rows are written and confirmed by a
    /// fresh read.
    #[test]
    fn the_p40i_batch_seven_reads_and_controls_its_confirmed_state() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3955);
        let settings = list_settings(dir.path(), &mac, &[]);
        let mut ids = setting_ids(&settings);
        ids.sort_unstable();
        let mut wanted = vec![
            "adaptiveNoiseCanceling",
            "ambientSoundMode",
            "ancPersonalizedToEarCanal",
            "autoPowerOff",
            "batteryLevelLeft",
            "batteryLevelRight",
            "caseBatteryLevel",
            "customEqualizerProfile",
            "presetEqualizerProfile",
            "dualConnections",
            "exportCustomEqualizerProfiles",
            "exportCustomEqualizerProfilesOutput",
            "firmwareVersionLeft",
            "firmwareVersionRight",
            "importCustomEqualizerProfiles",
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "leftTriplePress",
            "limitHighVolume",
            "limitHighVolumeDbLimit",
            "limitHighVolumeRefreshRate",
            "lowBatteryPrompt",
            "manualNoiseCanceling",
            "multiSceneNoiseCanceling",
            "noiseCancelingMode",
            "noiseCancelingModeInCycle",
            "normalModeInCycle",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
            "rightTriplePress",
            "touchTone",
            "transparencyMode",
            "transparencyModeInCycle",
            "twsStatus",
            "volumeAdjustments",
            "windNoiseDetected",
            "windNoiseSuppression",
            "hostDevice",
            "isChargingLeft",
            "isChargingRight",
        ];
        wanted.sort_unstable();
        assert_eq!(
            wanted, ids,
            "the P40i lists the settings its confirmed state reports"
        );
        for (id, value) in [
            ("adaptiveNoiseCanceling", "Weak"),
            ("ambientSoundMode", "NoiseCanceling"),
            ("autoPowerOff", "30m"),
            ("batteryLevelLeft", "100%"),
            ("batteryLevelRight", "100%"),
            ("caseBatteryLevel", "60%"),
            ("firmwareVersionLeft", "01.61"),
            ("firmwareVersionRight", "01.61"),
            ("multiSceneNoiseCanceling", "Outdoor"),
            ("noiseCancelingMode", "MultiScene"),
            ("transparencyMode", "VocalMode"),
            ("twsStatus", "Connected"),
            ("windNoiseDetected", "false"),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "string", "value": value}),
                "the P40i reports its confirmed {id}"
            );
        }
        for (id, value) in [
            ("ancPersonalizedToEarCanal", true),
            ("dualConnections", true),
            ("limitHighVolume", true),
            ("lowBatteryPrompt", true),
            ("noiseCancelingModeInCycle", true),
            ("normalModeInCycle", true),
            ("touchTone", false),
            ("transparencyModeInCycle", false),
            ("windNoiseSuppression", true),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "bool", "value": value}),
                "the P40i reads its confirmed {id}"
            );
        }
        for (id, value) in [("limitHighVolumeDbLimit", 95), ("manualNoiseCanceling", 5)] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "i32", "value": value}),
                "the P40i reports its confirmed {id}"
            );
        }
        for (id, value) in [
            ("leftSinglePress", serde_json::Value::Null),
            ("rightSinglePress", serde_json::Value::Null),
            ("leftDoublePress", serde_json::json!("NextSong")),
            ("rightDoublePress", serde_json::json!("PlayPause")),
            ("leftTriplePress", serde_json::json!("AmbientSoundMode")),
            ("rightTriplePress", serde_json::Value::Null),
            ("leftLongPress", serde_json::json!("AmbientSoundMode")),
            ("rightLongPress", serde_json::json!("AmbientSoundMode")),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "optionalString", "value": value}),
                "the P40i reads its confirmed {id}"
            );
        }
        assert_eq!(
            get_setting_json(dir.path(), &mac, "limitHighVolumeRefreshRate"),
            serde_json::json!({"type": "string", "value": "RealTime"}),
            "the P40i reports its confirmed refresh rate"
        );
        assert_eq!(
            get_setting_json(dir.path(), &mac, "volumeAdjustments"),
            serde_json::json!({"type": "i16Vec", "value": [30, 20, -20, 20, 10, 20, 30, 30]}),
            "the P40i reports its confirmed curve"
        );
        let writes = [
            "ambientSoundMode=Transparency",
            "transparencyMode=FullyTransparent",
            "noiseCancelingMode=Manual",
            "manualNoiseCanceling=3",
            "multiSceneNoiseCanceling=Indoor",
            "windNoiseSuppression=false",
            "ancPersonalizedToEarCanal=false",
            "normalModeInCycle=false",
            "transparencyModeInCycle=true",
            "noiseCancelingModeInCycle=false",
            "limitHighVolume=false",
            "limitHighVolumeDbLimit=90",
            "limitHighVolumeRefreshRate=10s",
            "dualConnections=false",
            "touchTone=true",
            "lowBatteryPrompt=false",
            "autoPowerOff=60m",
        ];
        let expected: Vec<(&str, serde_json::Value)> =
            writes.iter().map(|write| reported_after(write)).collect();
        let reads: Vec<&str> = expected.iter().map(|(id, _)| *id).collect();
        let values = write_and_read_back(dir.path(), &mac, &writes, &reads);
        assert_reported(&values, &expected);
        let write_curve = "volumeAdjustments=10,-20,30,-40,50,-60,70,-80";
        let values = write_and_read_back(dir.path(), &mac, &[write_curve], &["volumeAdjustments"]);
        assert_eq!(
            values[0]["value"],
            serde_json::json!({"type": "i16Vec", "value": [10, -20, 30, -40, 50, -60, 70, -80]}),
            "the P40i confirms its curve"
        );
        save_and_apply_custom_profile(dir.path(), &mac);
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "resetButtonsToDefault=true",
            ],
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "the P40i reset failed: {stdout}");
        assert!(
            stdout.contains("resetButtonsToDefault: accepted (acknowledged)"),
            "{stdout}"
        );
    }

    /// The batch-seven Liberty 5 lists and reads its own confirmed state: both earbud batteries, the charging case,
    /// the firmware pair, the TWS status, the ambient mode with its manual noise-canceling and transportation
    /// fields, the wind suppression and its read-only sensor, the three mode-cycle flags, the eight press actions,
    /// the limiter, multipoint, LDAC, the wear, tone, leak, gaming, touch and prompt rows, the user curve and a
    /// saved profile. The mode-cycle, limiter, multipoint, LDAC and button rows are written and confirmed by a
    /// fresh read.
    #[test]
    fn the_liberty_five_batch_seven_controls_its_confirmed_state() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3957);
        let settings = list_settings(dir.path(), &mac, &[]);
        let mut ids = setting_ids(&settings);
        ids.sort_unstable();
        let mut wanted = vec![
            "ambientSoundMode",
            "autoPowerOff",
            "batteryLevelLeft",
            "batteryLevelRight",
            "caseBatteryLevel",
            "customEqualizerProfile",
            "presetEqualizerProfile",
            "dualConnections",
            "exportCustomEqualizerProfiles",
            "exportCustomEqualizerProfilesOutput",
            "firmwareVersionLeft",
            "firmwareVersionRight",
            "gamingMode",
            "importCustomEqualizerProfiles",
            "ldac",
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "leftTriplePress",
            "limitHighVolume",
            "limitHighVolumeDbLimit",
            "limitHighVolumeRefreshRate",
            "lowBatteryPrompt",
            "manualNoiseCanceling",
            "noiseCancelingMode",
            "noiseCancelingModeInCycle",
            "normalModeInCycle",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
            "rightTriplePress",
            "soundLeakCompensation",
            "touchTone",
            "transparencyMode",
            "transparencyModeInCycle",
            "transportationMode",
            "twsStatus",
            "volumeAdjustments",
            "wearingDetection",
            "wearingTone",
            "windNoiseDetected",
            "windNoiseSuppression",
            "hostDevice",
            "isChargingLeft",
            "isChargingRight",
        ];
        wanted.sort_unstable();
        assert_eq!(
            wanted, ids,
            "the Liberty 5 lists the settings its confirmed state reports"
        );
        for (id, value) in [
            ("ambientSoundMode", "NoiseCanceling"),
            ("autoPowerOff", "30m"),
            ("batteryLevelLeft", "90%"),
            ("batteryLevelRight", "90%"),
            ("caseBatteryLevel", "30%"),
            ("firmwareVersionLeft", "03.90"),
            ("firmwareVersionRight", "03.90"),
            ("noiseCancelingMode", "Manual"),
            ("transparencyMode", "FullyTransparent"),
            ("transportationMode", "Plane"),
            ("twsStatus", "Connected"),
            ("windNoiseDetected", "false"),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "string", "value": value}),
                "the Liberty 5 reports its confirmed {id}"
            );
        }
        for (id, value) in [
            ("dualConnections", true),
            ("gamingMode", false),
            ("ldac", false),
            ("limitHighVolume", false),
            ("lowBatteryPrompt", true),
            ("noiseCancelingModeInCycle", true),
            ("normalModeInCycle", false),
            ("soundLeakCompensation", false),
            ("touchTone", true),
            ("transparencyModeInCycle", true),
            ("wearingDetection", true),
            ("wearingTone", true),
            ("windNoiseSuppression", false),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "bool", "value": value}),
                "the Liberty 5 reads its confirmed {id}"
            );
        }
        for (id, value) in [("limitHighVolumeDbLimit", 90), ("manualNoiseCanceling", 5)] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "i32", "value": value}),
                "the Liberty 5 reports its confirmed {id}"
            );
        }
        for (id, value) in [
            ("leftSinglePress", serde_json::json!("PlayPause")),
            ("rightSinglePress", serde_json::json!("PlayPause")),
            ("leftDoublePress", serde_json::json!("PreviousSong")),
            ("rightDoublePress", serde_json::json!("NextSong")),
            ("leftTriplePress", serde_json::Value::Null),
            ("rightTriplePress", serde_json::Value::Null),
            ("leftLongPress", serde_json::json!("AmbientSoundMode")),
            ("rightLongPress", serde_json::json!("AmbientSoundMode")),
        ] {
            assert_eq!(
                get_setting_json(dir.path(), &mac, id),
                serde_json::json!({"type": "optionalString", "value": value}),
                "the Liberty 5 reads its confirmed {id}"
            );
        }
        assert_eq!(
            get_setting_json(dir.path(), &mac, "limitHighVolumeRefreshRate"),
            serde_json::json!({"type": "string", "value": "RealTime"}),
            "the Liberty 5 reports its confirmed refresh rate"
        );
        assert_eq!(
            get_setting_json(dir.path(), &mac, "volumeAdjustments"),
            serde_json::json!({"type": "i16Vec", "value": [0, 0, 0, 0, 0, 0, 0, 0]}),
            "the Liberty 5 reports its confirmed curve"
        );
        let writes = [
            "ambientSoundMode=Transparency",
            "transparencyMode=VocalMode",
            "noiseCancelingMode=Manual",
            "manualNoiseCanceling=3",
            "transportationMode=Car",
            "windNoiseSuppression=true",
            "gamingMode=true",
            "soundLeakCompensation=true",
            "wearingTone=false",
            "wearingDetection=false",
            "ldac=true",
            "dualConnections=false",
            "normalModeInCycle=true",
            "transparencyModeInCycle=false",
            "noiseCancelingModeInCycle=false",
            "limitHighVolume=true",
            "limitHighVolumeDbLimit=85",
            "limitHighVolumeRefreshRate=10s",
            "touchTone=false",
            "lowBatteryPrompt=false",
            "autoPowerOff=60m",
            "leftSinglePress=VolumeUp",
            "rightSinglePress=VolumeUp",
            "leftDoublePress=VolumeUp",
            "rightDoublePress=VolumeUp",
            "leftTriplePress=VolumeUp",
            "rightTriplePress=VolumeUp",
            "leftLongPress=VolumeUp",
            "rightLongPress=VolumeUp",
        ];
        let expected: Vec<(&str, serde_json::Value)> =
            writes.iter().map(|write| reported_after(write)).collect();
        let reads: Vec<&str> = expected.iter().map(|(id, _)| *id).collect();
        let values = write_and_read_back(dir.path(), &mac, &writes, &reads);
        assert_reported(&values, &expected);
        let write_curve = "volumeAdjustments=10,-20,30,-40,50,-60,70,-80";
        let values = write_and_read_back(dir.path(), &mac, &[write_curve], &["volumeAdjustments"]);
        assert_eq!(
            values[0]["value"],
            serde_json::json!({"type": "i16Vec", "value": [10, -20, 30, -40, 50, -60, 70, -80]}),
            "the Liberty 5 confirms its curve"
        );
        save_and_apply_custom_profile(dir.path(), &mac);
        let output = run(
            dir.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "resetButtonsToDefault=true",
            ],
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "the Liberty 5 reset failed: {stdout}"
        );
        assert!(
            stdout.contains("resetButtonsToDefault: accepted (acknowledged)"),
            "{stdout}"
        );
    }

    /// The per-code values one D1202 family code's confirmed state reports.
    struct D1202Expected<'a> {
        model: &'a str,
        firmware: &'a str,
        batteries: [&'a str; 3],
        auto_power_off: &'a str,
        db_limit: i32,
        curve: [i16; 8],
        buttons: [Option<&'a str>; 8],
    }

    /// One P31i/R60i NC code of the batch-seven D1202 family: the two public codes share a driver, a frame format
    /// and a settings catalog, and are told apart by the connection metadata; each reports its own measured
    /// firmware, battery percentages, limit, curve and press actions. The acknowledged reset and the supported
    /// sound-mode, multipoint, LDAC, spatial-audio, touch and limiter rows are confirmed by fresh reads; until the
    /// session exposes a spatial-audio mode command the `spatialAudioMode` row stays out of the catalog.
    fn check_d1202_family(dir: &Path, expected: D1202Expected) {
        let D1202Expected {
            model,
            firmware,
            batteries,
            auto_power_off,
            db_limit,
            curve,
            buttons,
        } = expected;
        let mac = add_demo(dir, model);
        let settings = list_settings(dir, &mac, &[]);
        let mut ids = setting_ids(&settings);
        ids.sort_unstable();
        let mut wanted = vec![
            "ambientSoundMode",
            "autoPowerOff",
            "batteryLevelLeft",
            "batteryLevelRight",
            "caseBatteryLevel",
            "customEqualizerProfile",
            "presetEqualizerProfile",
            "dualConnections",
            "exportCustomEqualizerProfiles",
            "exportCustomEqualizerProfilesOutput",
            "firmwareVersionLeft",
            "firmwareVersionRight",
            "hostDevice",
            "importCustomEqualizerProfiles",
            "ldac",
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "leftTriplePress",
            "limitHighVolume",
            "limitHighVolumeDbLimit",
            "limitHighVolumeRefreshRate",
            "lowBatteryPrompt",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
            "rightTriplePress",
            "spatialAudio",
            "touchTone",
            "twsStatus",
            "volumeAdjustments",
            "isChargingLeft",
            "isChargingRight",
            "adaptiveNoiseCanceling",
            "manualNoiseCanceling",
            "multiSceneNoiseCanceling",
            "noiseCancelingMode",
            "realTimeAdaptiveNoiseCanceling",
            "spatialAudioMode",
            "transparencyMode",
            "windNoiseDetected",
            "windNoiseSuppression",
        ];
        wanted.sort_unstable();
        assert_eq!(
            wanted, ids,
            "the {model} lists the settings its confirmed state reports"
        );
        for (id, value) in [
            ("ambientSoundMode", "NoiseCanceling"),
            ("autoPowerOff", auto_power_off),
            ("batteryLevelLeft", batteries[0]),
            ("batteryLevelRight", batteries[1]),
            ("caseBatteryLevel", batteries[2]),
            ("firmwareVersionLeft", firmware),
            ("firmwareVersionRight", firmware),
            ("hostDevice", "Right"),
            ("twsStatus", "Connected"),
        ] {
            assert_eq!(
                get_setting_json(dir, &mac, id),
                serde_json::json!({"type": "string", "value": value}),
                "the {model} reports its confirmed {id}"
            );
        }
        for (id, value) in [
            ("dualConnections", true),
            ("ldac", false),
            ("lowBatteryPrompt", true),
            ("spatialAudio", false),
            ("touchTone", true),
        ] {
            assert_eq!(
                get_setting_json(dir, &mac, id),
                serde_json::json!({"type": "bool", "value": value}),
                "the {model} reads its confirmed {id}"
            );
        }
        assert_eq!(
            get_setting_json(dir, &mac, "limitHighVolumeDbLimit"),
            serde_json::json!({"type": "i32", "value": db_limit}),
            "the {model} reports its confirmed limiter level"
        );
        for (id, value) in [
            ("leftSinglePress", buttons[0]),
            ("rightSinglePress", buttons[1]),
            ("leftDoublePress", buttons[2]),
            ("rightDoublePress", buttons[3]),
            ("leftTriplePress", buttons[4]),
            ("rightTriplePress", buttons[5]),
            ("leftLongPress", buttons[6]),
            ("rightLongPress", buttons[7]),
        ] {
            assert_eq!(
                get_setting_json(dir, &mac, id),
                serde_json::json!({"type": "optionalString", "value": value}),
                "the {model} reads its confirmed {id}"
            );
        }
        assert_eq!(
            get_setting_json(dir, &mac, "volumeAdjustments"),
            serde_json::json!({"type": "i16Vec", "value": curve}),
            "the {model} reports its confirmed curve"
        );
        let writes = [
            "ambientSoundMode=Transparency",
            "autoPowerOff=10m",
            "dualConnections=false",
            "ldac=true",
            "limitHighVolume=true",
            "limitHighVolumeDbLimit=85",
            "limitHighVolumeRefreshRate=10s",
            "lowBatteryPrompt=false",
            "spatialAudio=true",
            "touchTone=false",
            "leftSinglePress=VolumeUp",
            "rightSinglePress=VolumeUp",
            "leftDoublePress=VolumeUp",
            "rightDoublePress=VolumeUp",
            "leftTriplePress=VolumeUp",
            "rightTriplePress=VolumeUp",
            "leftLongPress=VolumeUp",
            "rightLongPress=VolumeUp",
        ];
        let expected: Vec<(&str, serde_json::Value)> =
            writes.iter().map(|write| reported_after(write)).collect();
        let reads: Vec<&str> = expected.iter().map(|(id, _)| *id).collect();
        let values = write_and_read_back(dir, &mac, &writes, &reads);
        assert_reported(&values, &expected);
        let write_curve = "volumeAdjustments=10,-20,30,-40,50,-60,70,-80";
        let values = write_and_read_back(dir, &mac, &[write_curve], &["volumeAdjustments"]);
        assert_eq!(
            values[0]["value"],
            serde_json::json!({"type": "i16Vec", "value": [10, -20, 30, -40, 50, -60, 70, -80]}),
            "the {model} confirms its curve"
        );
        save_and_apply_custom_profile(dir, &mac);
        let output = run(
            dir,
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "resetButtonsToDefault=true",
            ],
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "the {model} reset failed: {stdout}"
        );
        assert!(
            stdout.contains("resetButtonsToDefault: accepted (acknowledged)"),
            "{stdout}"
        );
    }

    /// The batch-seven D1202 family: the P31i and R60i NC codes share one driver and one catalog but report their
    /// own measured state, and the demonstration pairing of each public code selects its own responder.
    #[test]
    fn the_d1202_family_batch_seven_controls_its_confirmed_state() {
        let dir = tempdir().expect("temporary directory");
        check_d1202_family(
            dir.path(),
            D1202Expected {
                model: D1202,
                firmware: "01.83",
                batteries: ["100%", "100%", "40%"],
                auto_power_off: "30m",
                db_limit: 90,
                curve: [0, 0, 0, 0, 0, 0, 0, 0],
                buttons: [
                    None,
                    None,
                    Some("NextSong"),
                    Some("PlayPause"),
                    None,
                    None,
                    Some("AmbientSoundMode"),
                    Some("AmbientSoundMode"),
                ],
            },
        );
        check_d1202_family(
            dir.path(),
            D1202Expected {
                model: D1202C,
                firmware: "04.89",
                batteries: ["100%", "100%", "100%"],
                auto_power_off: "60m",
                db_limit: 95,
                curve: [11, 20, 16, 8, 1, 3, 16, 31],
                buttons: [
                    Some("VolumeDown"),
                    Some("VolumeUp"),
                    Some("PlayPause"),
                    Some("PlayPause"),
                    Some("AmbientSoundMode"),
                    Some("AmbientSoundMode"),
                    Some("PreviousSong"),
                    Some("NextSong"),
                ],
            },
        );
    }
    /// The 22 shared legacy preset names, in the order the shared table selects them.
    ///
    /// These are the CLI identifiers of the legacy registrations, repeated by the A3909/A3949 tables; the
    /// wave-2 CLI test names the exact option list of every family instead of trusting the catalog's own copy.
    const COMMON_PRESET_NAMES: &[&str] = &[
        "SoundcoreSignature",
        "Acoustic",
        "BassBooster",
        "BassReducer",
        "Classical",
        "Podcast",
        "Dance",
        "Deep",
        "Electronic",
        "Flat",
        "HipHop",
        "Jazz",
        "Latin",
        "Lounge",
        "Piano",
        "Pop",
        "RnB",
        "Rock",
        "SmallSpeakers",
        "SpokenWord",
        "TrebleBooster",
        "TrebleReducer",
    ];
    const TYPE_TWO_PRESET_NAMES: &[&str] = &[
        "SoundcoreSignature",
        "Acoustic",
        "BassBooster",
        "BassReducer",
        "Classical",
        "Podcast",
        "Dance",
        "Deep",
        "Electronic",
        "Flat",
        "HipHop",
        "Jazz",
        "Latin",
        "Lounge",
        "Piano",
        "Pop",
        "RnB",
        "Rock",
        "SmallSpeakers",
        "SpokenWord",
        "TrebleBooster",
        "TrebleReducer",
    ];
    const Q11I_PRESET_NAMES: &[&str] = &[
        "SoundcoreSignature",
        "Acoustic",
        "BassReducer",
        "Classical",
        "Podcast",
        "Dance",
        "Deep",
        "Electronic",
        "Flat",
        "HipHop",
        "Jazz",
        "Latin",
        "Lounge",
        "Piano",
        "Pop",
        "RnB",
        "Rock",
        "SmallSpeakers",
        "SpokenWord",
        "TrebleBooster",
        "TrebleReducer",
        "BassBooster",
    ];
    const SPACE_A40_PRESET_NAMES: &[&str] = &[
        "SoundcoreSignature",
        "Acoustic",
        "BassReducer",
        "Classical",
        "Podcast",
        "Dance",
        "Deep",
        "Electronic",
        "Flat",
        "HipHop",
        "Jazz",
        "Latin",
        "Lounge",
        "Piano",
        "Pop",
        "RnB",
        "Rock",
        "SmallSpeakers",
        "SpokenWord",
        "TrebleBooster",
        "TrebleReducer",
    ];
    const C30I_PRESET_NAMES: &[&str] = &["SoundcoreSignature"];
    const A3876_PRESET_NAMES: &[&str] = &[
        "SoundcoreSignature",
        "Balanced",
        "BassBooster",
        "Classical",
        "SpokenWord",
        "Dance",
        "Deep",
        "Electronic",
        "Flat",
        "HipHop",
        "Jazz",
        "Latin",
        "Lounge",
        "Piano",
        "Pop",
        "RnB",
        "Rock",
        "SmallSpeakers",
        "Podcast",
        "TrebleBooster",
        "TrebleReducer",
        "VolumeBooster",
    ];
    const A3944_PRESET_NAMES: &[&str] = &[
        "SoundcoreSignature",
        "Acoustic",
        "BassBooster",
        "BassReducer",
        "Classical",
        "Podcast",
        "Dance",
        "Deep",
        "Electronic",
        "Flat",
        "HipHop",
        "Jazz",
        "Latin",
        "Lounge",
        "Piano",
        "Pop",
        "RnB",
        "Rock",
        "SmallSpeakers",
        "SpokenWord",
        "TrebleBooster",
        "TrebleReducer",
    ];
    const A3952_PRESET_NAMES: &[&str] = &[
        "SoundcoreSignature",
        "Acoustic",
        "BassBooster",
        "BassReducer",
        "Classical",
        "Podcast",
        "Dance",
        "Deep",
        "Electronic",
        "Flat",
        "HipHop",
        "Jazz",
        "Latin",
        "Lounge",
        "Piano",
        "Pop",
        "RnB",
        "Rock",
        "SmallSpeakers",
        "SpokenWord",
        "TrebleBooster",
        "TrebleReducer",
    ];
    const D1101_PRESET_NAMES: &[&str] = &[
        "SoundcoreSignature",
        "BassBooster",
        "Classical",
        "Podcast",
        "TrebleBooster",
        "VolumeBooster",
    ];

    /// The wave-2 factory preset tables: every model whose legacy registration names a table, with the exact
    /// option list the CLI contract reports. The A3116, A3949 and A3909 keep their own existing tests.
    const WAVE_TWO_PRESET_TABLES: &[(&str, &[&str])] = &[
        (A3004, COMMON_PRESET_NAMES),
        (A3027, COMMON_PRESET_NAMES),
        (A3028, COMMON_PRESET_NAMES),
        (A3029, COMMON_PRESET_NAMES),
        (A3030, COMMON_PRESET_NAMES),
        (A3031, COMMON_PRESET_NAMES),
        (A3033, COMMON_PRESET_NAMES),
        (A3926, COMMON_PRESET_NAMES),
        (A3930, COMMON_PRESET_NAMES),
        (A3931, COMMON_PRESET_NAMES),
        (A3933, COMMON_PRESET_NAMES),
        (A3935, COMMON_PRESET_NAMES),
        (A3939, COMMON_PRESET_NAMES),
        (A3945, COMMON_PRESET_NAMES),
        (A3951, COMMON_PRESET_NAMES),
        (A3388, TYPE_TWO_PRESET_NAMES),
        (A3936, TYPE_TWO_PRESET_NAMES),
        (A3947, TYPE_TWO_PRESET_NAMES),
        (A3948, TYPE_TWO_PRESET_NAMES),
        (A3953, TYPE_TWO_PRESET_NAMES),
        (A3954, TYPE_TWO_PRESET_NAMES),
        (A3955, TYPE_TWO_PRESET_NAMES),
        (A3957, TYPE_TWO_PRESET_NAMES),
        (A3959, TYPE_TWO_PRESET_NAMES),
        (A3968, TYPE_TWO_PRESET_NAMES),
        (D1202, TYPE_TWO_PRESET_NAMES),
        (D1202C, TYPE_TWO_PRESET_NAMES),
        (A3005, Q11I_PRESET_NAMES),
        (A3035, Q11I_PRESET_NAMES),
        (A3062, Q11I_PRESET_NAMES),
        (A3040, SPACE_A40_PRESET_NAMES),
        (A3330, C30I_PRESET_NAMES),
        (A3876, A3876_PRESET_NAMES),
        (A3944, A3944_PRESET_NAMES),
        (A3952, A3952_PRESET_NAMES),
        (D1101, D1101_PRESET_NAMES),
    ];

    /// Every model whose legacy registration names a factory table lists that table through `list-settings`
    /// with the legacy names in the table's own order, and the demo states (which report a user curve) keep the
    /// optional selection unset. The models whose legacy registration also admits the write apply a factory
    /// preset and read its name back; the three families whose virtual responder does not apply the curve
    /// (A3936, A3952, A3968) get the typed unconfirmed result instead of a silent `applied`.
    #[test]
    fn the_legacy_factory_preset_tables_are_listed_and_applied_for_every_registered_model() {
        let dir = tempdir().expect("temporary directory");
        for &(model, expected) in WAVE_TWO_PRESET_TABLES {
            let mac = add_demo(dir.path(), model);

            let settings = list_settings(dir.path(), &mac, &[]);
            let entry = &settings["presetEqualizerProfile"];
            assert_eq!(
                "optionalSelect", entry["type"],
                "{model} lists the preset as an optional select"
            );
            let options = entry["setting"]["options"]
                .as_array()
                .unwrap_or_else(|| panic!("{model} lists preset options"));
            assert_eq!(
                expected,
                options
                    .iter()
                    .map(|option| option.as_str().expect("a preset name"))
                    .collect::<Vec<_>>(),
                "{model} lists the legacy table in its own order"
            );
            let localized_options = entry["setting"]["localizedOptions"]
                .as_array()
                .unwrap_or_else(|| panic!("{model} lists localized preset options"));
            assert_eq!(
                expected
                    .iter()
                    .map(
                        |name| openscl4_lib::client::equalizer::factory_preset_label(name)
                            .unwrap_or_else(|| (*name).to_owned())
                    )
                    .collect::<Vec<_>>(),
                localized_options
                    .iter()
                    .map(|label| label.as_str().expect("a localized preset label").to_owned())
                    .collect::<Vec<_>>(),
                "{model} shows the localized labels of its factory preset table"
            );
            // The demo states differ in what the captured curve reports; a factory name is accepted only
            // when the model's own table names it, never a foreign one.
            let current = get_setting_json(dir.path(), &mac, "presetEqualizerProfile");
            assert_eq!(
                serde_json::json!("optionalString"),
                current["type"],
                "{model} reports an optional preset selection"
            );
            assert!(
                current["value"].is_null()
                    || current["value"]
                        .as_str()
                        .is_some_and(|value| expected.contains(&value)),
                "{model} reports a preset of its own table: {current}"
            );

            let name = if expected.contains(&"Piano") {
                "Piano"
            } else if expected.contains(&"Classical") {
                "Classical"
            } else {
                expected[0]
            };
            let output = run(
                dir.path(),
                &[
                    "device",
                    "--mac-address",
                    &mac,
                    "setting",
                    "--set",
                    &format!("presetEqualizerProfile={name}"),
                    "--get",
                    "presetEqualizerProfile",
                ],
            );
            let applies = !matches!(model, A3936 | A3952 | A3968);
            if applies {
                assert!(
                    output.status.success(),
                    "{model} failed to apply {name}: {}",
                    String::from_utf8_lossy(&output.stderr)
                );
                let stdout = String::from_utf8_lossy(&output.stdout);
                // The `--get` runs in the same invocation as the write: the demo responder starts from its
                // captured state on every invocation, so the read-back is what proves the applied value.
                assert!(
                    stdout.contains(&format!(
                        "presetEqualizerProfile: applied (OptionalString(Some(\"{name}\")))"
                    )),
                    "{model} confirms {name}: {stdout}"
                );
            } else {
                assert_eq!(
                    Some(1),
                    output.status.code(),
                    "{model} keeps the unconfirmed curve"
                );
                let stderr = String::from_utf8_lossy(&output.stderr);
                assert!(
                    stderr.contains("unconfirmed") && stderr.contains("requested EqualizerSetting"),
                    "{model} reports the typed unconfirmed result: {stderr}"
                );
            }
        }
    }

    /// The Q11i family's own BassBooster identifier (`0x7e7e`) is one entry of the legacy table, not the common
    /// id 2: writing the preset by name reaches the wire and the confirmed state reports it back.
    #[test]
    fn the_q11i_family_writes_its_own_bass_booster_identifier() {
        let dir = tempdir().expect("temporary directory");
        for model in [A3005, A3035, A3062] {
            let mac = add_demo(dir.path(), model);
            let output = run(
                dir.path(),
                &[
                    "device",
                    "--mac-address",
                    &mac,
                    "setting",
                    "--set",
                    "presetEqualizerProfile=BassBooster",
                    "--get",
                    "presetEqualizerProfile",
                ],
            );
            assert!(
                output.status.success(),
                "{model} failed to apply BassBooster: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(
                String::from_utf8_lossy(&output.stdout).contains(
                    "presetEqualizerProfile: applied (OptionalString(Some(\"BassBooster\")))"
                ),
                "{model} confirms BassBooster: {}",
                String::from_utf8_lossy(&output.stdout)
            );
        }
    }

    #[test]
    fn imported_equalizer_profile_is_available_through_the_device_session() {
        let source = tempdir().expect("source directory");
        let destination = tempdir().expect("destination directory");
        let mac = add_demo(source.path(), A3954);
        let saved = run(
            source.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "customEqualizerProfile=+OldProfile",
            ],
        );
        assert_eq!(
            saved.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&saved.stderr)
        );
        let source_db = source.path().join("database.sqlite");
        let before = std::fs::read(&source_db).expect("source bytes");
        let imported = cli(destination.path())
            .arg("import-database")
            .arg(&source_db)
            .output()
            .expect("import chosen database");
        assert_eq!(
            imported.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&imported.stderr)
        );
        let applied = run(
            destination.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "customEqualizerProfile=OldProfile",
            ],
        );
        assert_eq!(
            applied.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&applied.stderr)
        );
        assert!(
            String::from_utf8_lossy(&applied.stdout).contains("customEqualizerProfile: applied")
        );
        let removed = run(
            destination.path(),
            &[
                "device",
                "--mac-address",
                &mac,
                "setting",
                "--set",
                "customEqualizerProfile=-OldProfile",
            ],
        );
        assert_eq!(
            removed.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&removed.stderr)
        );
        assert_eq!(std::fs::read(&source_db).expect("source unchanged"), before);
        assert_eq!(
            rusqlite::Connection::open(destination.path().join("database.sqlite"))
                .expect("destination")
                .query_row("SELECT count(*) FROM equalizer_profile", [], |row| row
                    .get::<_, i64>(0))
                .expect("remaining profiles"),
            0
        );
    }

    #[test]
    fn verbose_session_commands_do_not_publish_addresses_or_serials() {
        let directory = tempdir().expect("isolated saved-device store");
        let address = "01:23:45:67:89:AB";
        let add = run(
            directory.path(),
            &[
                "paired-devices",
                "add",
                "--mac-address",
                address,
                "--model",
                A3954,
                "--demo",
            ],
        );
        assert_eq!(
            add.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&add.stderr)
        );
        for args in [
            &[
                "-vvv",
                "device",
                "--mac-address",
                address,
                "list-settings",
                "--json",
            ][..],
            &["-vvv", "scenario", "--mock-model", "A3954"][..],
        ] {
            let output = cli(directory.path())
                .args(args)
                .env("RUST_LOG", "trace")
                .output()
                .expect("run protected session command");
            assert_eq!(
                output.status.code(),
                Some(0),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let json: Value = serde_json::from_slice(&output.stdout).expect("session JSON");
            assert!(!json.is_null());
            for bytes in [&output.stdout, &output.stderr] {
                let content = String::from_utf8_lossy(bytes).to_ascii_lowercase();
                assert!(!content.contains(&address.to_ascii_lowercase()));
                assert!(!content.contains("01-23-45-67-89-ab"));
                assert!(!content.contains("/org/bluez/"));
                assert!(!content.contains("serialnumber"));
            }
        }
    }
}
