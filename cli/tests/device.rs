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

    fn cli(dir: &Path) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_openscq30"));
        cmd.env("XDG_CONFIG_HOME", dir);
        // `dirs` ignores XDG_CONFIG_HOME on Windows, so isolate the Windows dirs too.
        cmd.env("APPDATA", dir);
        cmd.env("LOCALAPPDATA", dir);
        cmd.env("OPENSCQ30_DATABASE_PATH", dir.join("database.sqlite"));
        cmd
    }

    fn run(dir: &Path, args: &[&str]) -> std::process::Output {
        cli(dir).args(args).output().expect("run the CLI")
    }

    fn add_demo(dir: &Path, model: &str) -> String {
        let mac = match model {
            A3954 => "00:00:00:00:00:00",
            A3953 => "00:00:00:00:00:01",
            A3031 => "00:00:00:00:00:02",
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
}
