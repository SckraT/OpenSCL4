//! Wave-1 information parity on the command line: the measured battery charging
//! flags and the TWS host device.
//!
//! Each model opens its own virtual responder, so the expected value is the one
//! `core/data` records for that model. The rows come from the shared catalog the
//! desktop pilot reads through, so this is the same availability rule both
//! clients use.

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::process::Command;

    use serde_json::Value;
    use tempfile::tempdir;

    const A3004: &str = "SoundcoreA3004";
    const A3005: &str = "SoundcoreA3005";
    const A3027: &str = "SoundcoreA3027";
    const A3028: &str = "SoundcoreA3028";
    const A3029: &str = "SoundcoreA3029";
    const A3030: &str = "SoundcoreA3030";
    const A3031: &str = "SoundcoreA3031";
    const A3033: &str = "SoundcoreA3033";
    const A3062: &str = "SoundcoreA3062";
    const A3116: &str = "SoundcoreA3116";
    const A3330: &str = "SoundcoreA3330";
    const A3388: &str = "SoundcoreA3388";
    const A3876: &str = "SoundcoreA3876";
    const A3909: &str = "SoundcoreA3909";
    const A3926: &str = "SoundcoreA3926";
    const A3930: &str = "SoundcoreA3930";
    const A3931: &str = "SoundcoreA3931";
    const A3933: &str = "SoundcoreA3933";
    const A3935: &str = "SoundcoreA3935";
    const A3936: &str = "SoundcoreA3936";
    const A3939: &str = "SoundcoreA3939";
    const A3944: &str = "SoundcoreA3944";
    const A3945: &str = "SoundcoreA3945";
    const A3947: &str = "SoundcoreA3947";
    const A3948: &str = "SoundcoreA3948";
    const A3949: &str = "SoundcoreA3949";
    const A3951: &str = "SoundcoreA3951";
    const A3952: &str = "SoundcoreA3952";
    const A3953: &str = "SoundcoreA3953";
    const A3954: &str = "SoundcoreA3954";
    const A3955: &str = "SoundcoreA3955";
    const A3957: &str = "SoundcoreA3957";
    const A3959: &str = "SoundcoreA3959";
    const A3968: &str = "SoundcoreA3968";
    const D1101: &str = "SoundcoreD1101";
    const D1202: &str = "SoundcoreD1202";
    const D1202C: &str = "SoundcoreD1202C";
    const D1301: &str = "SoundcoreD1301";

    fn cli(dir: &Path) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_openscl4-cli"));
        cmd.env("XDG_CONFIG_HOME", dir);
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
            A3116 => "00:00:00:00:00:03",
            A3949 => "00:00:00:00:00:04",
            A3909 => "00:00:00:00:00:05",
            A3951 => "00:00:00:00:00:06",
            D1301 => "00:00:00:00:00:07",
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
            "pairing {model} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        mac.to_owned()
    }

    fn list_settings(dir: &Path, mac: &str) -> Value {
        let output = run(
            dir,
            &[
                "device",
                "--mac-address",
                mac,
                "list-settings",
                "--json",
                "--no-categories",
            ],
        );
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

    /// The charging row text of one measured flag.
    fn charging(charging: bool) -> Value {
        serde_json::json!({
            "type": "string",
            "value": if charging { "Charging" } else { "NotCharging" },
        })
    }

    #[test]
    fn the_single_battery_families_report_the_measured_charging_flag() {
        let dir = tempdir().expect("temporary directory");
        for model in [
            A3004, A3005, A3027, A3028, A3029, A3030, A3033, A3062, A3116,
        ] {
            let mac = add_demo(dir.path(), model);
            assert_eq!(
                get_setting_json(dir.path(), &mac, "isCharging"),
                charging(false),
                "{model} reports its measured charging byte"
            );
            // A single-battery model has no per-earbud rows.
            let settings = list_settings(dir.path(), &mac);
            let ids = setting_ids(&settings);
            assert!(
                !ids.contains(&"isChargingLeft") && !ids.contains(&"isChargingRight"),
                "{model} lists no per-side charging rows: {ids:?}"
            );
        }
    }

    #[test]
    fn the_dual_battery_families_report_the_measured_per_side_charging_flags() {
        let dir = tempdir().expect("temporary directory");
        let expected: &[(&str, bool, bool)] = &[
            (A3031, false, true),
            (A3909, false, false),
            (A3926, false, true),
            (A3930, false, false),
            (A3931, false, false),
            (A3933, false, false),
            (A3935, false, false),
            (A3936, true, true),
            (A3939, false, false),
            (A3944, false, false),
            (A3945, false, false),
            (A3947, false, false),
            (A3948, false, false),
            (A3949, false, false),
            (A3951, true, false),
            (A3952, false, false),
            (A3953, false, false),
            (A3954, false, false),
            (A3955, false, true),
            (A3957, false, false),
            (A3959, false, false),
            (A3968, false, false),
            (D1202, false, false),
            (D1202C, false, false),
        ];
        for &(model, left, right) in expected {
            let mac = add_demo(dir.path(), model);
            assert_eq!(
                get_setting_json(dir.path(), &mac, "isChargingLeft"),
                charging(left),
                "{model} reports its measured left charging flag"
            );
            assert_eq!(
                get_setting_json(dir.path(), &mac, "isChargingRight"),
                charging(right),
                "{model} reports its measured right charging flag"
            );
            let settings = list_settings(dir.path(), &mac);
            let ids = setting_ids(&settings);
            assert!(
                !ids.contains(&"isCharging"),
                "{model} reports the pair through its per-side flags: {ids:?}"
            );
        }
    }

    #[test]
    fn the_tws_status_families_report_the_measured_host_device() {
        let dir = tempdir().expect("temporary directory");
        let expected: &[(&str, &str)] = &[
            (A3031, "Left"),
            (A3330, "Right"),
            (A3388, "Left"),
            (A3876, "Right"),
            (A3926, "Left"),
            (A3930, "Right"),
            (A3931, "Left"),
            (A3933, "Left"),
            (A3935, "Left"),
            (A3936, "Right"),
            (A3939, "Left"),
            (A3945, "Left"),
            (A3947, "Right"),
            (A3948, "Left"),
            (A3949, "Right"),
            (A3951, "Left"),
            (A3952, "Right"),
            (A3953, "Right"),
            (A3954, "Right"),
            (A3955, "Left"),
            (A3957, "Left"),
            (A3959, "Right"),
            (A3968, "Left"),
            (D1101, "Left"),
            (D1202, "Right"),
            (D1202C, "Right"),
            (D1301, "Right"),
        ];
        for &(model, host) in expected {
            let mac = add_demo(dir.path(), model);
            assert_eq!(
                get_setting_json(dir.path(), &mac, "hostDevice"),
                serde_json::json!({"type": "string", "value": host}),
                "{model} reports its measured TWS host"
            );
        }
    }

    #[test]
    fn a_model_without_the_legacy_tws_status_module_lists_no_host_device() {
        // The A3909 state carries the shared TWS bytes, but its legacy
        // registration mounts no `tws_status` module. The catalog follows the
        // registration instead of inventing a row the release window never had.
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3909);
        let settings = list_settings(dir.path(), &mac);
        assert!(
            !setting_ids(&settings).contains(&"hostDevice"),
            "the A3909 lists no host device"
        );
    }
}
