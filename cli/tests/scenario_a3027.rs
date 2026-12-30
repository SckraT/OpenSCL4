#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::process::Command;

    use serde_json::{Value, json};

    #[test]
    fn scenario_reads_the_virtual_a3027_reference_state() {
        assert_eq!(
            scenario("A3027", &[]),
            json!({
                "model": "A3027",
                "firmware": {"device": "01.20"},
                "battery": {"devicePercent": 100, "charging": false},
                "soundMode": "Normal",
                "noiseCancelingSubmode": "Transport",
                "wearingDetection": true,
            })
        );
    }

    #[test]
    fn scenario_reads_the_virtual_a3030_reference_state() {
        assert_eq!(
            scenario("A3030", &[]),
            json!({
                "model": "A3030",
                "firmware": {"device": "01.20"},
                "battery": {"devicePercent": 100, "charging": false},
                "soundMode": "Normal",
                "noiseCancelingSubmode": "Transport",
                "wearingDetection": true,
            })
        );
    }

    #[test]
    fn scenario_reads_the_virtual_a3031_identity_and_state() {
        assert_eq!(
            scenario("A3031", &[]),
            json!({
                "model": "A3031",
                "firmware": {"left": "01.10", "right": "01.20"},
                "battery": {"leftPercent": 100, "rightPercent": 80},
                "soundMode": "Normal",
                "noiseCancelingSubmode": "Transport",
                "twsConnected": true,
                "hostDevice": "Left",
                "touchTone": true,
                "sideTone": false,
            })
        );
    }

    #[test]
    fn scenario_cycles_the_a3027_noise_canceling_submode_and_restores_it() {
        let snapshot = scenario("A3027", &["--cycle-settings"]);
        assert_eq!(snapshot["soundMode"], "Normal");
        assert_eq!(snapshot["noiseCancelingSubmode"], "Transport");
        assert_eq!(
            snapshot["settingsCycle"]["noiseCancelingSubmode"],
            json!({
                "changed": {"result": "Applied", "noiseCancelingSubmode": "Indoor"},
                "restored": {"result": "Applied", "noiseCancelingSubmode": "Transport"},
            })
        );
    }

    #[test]
    fn scenario_cycles_the_a3030_noise_canceling_submode_and_restores_it() {
        let snapshot = scenario("A3030", &["--cycle-settings"]);
        assert_eq!(snapshot["soundMode"], "Normal");
        assert_eq!(snapshot["noiseCancelingSubmode"], "Transport");
        assert_eq!(
            snapshot["settingsCycle"]["noiseCancelingSubmode"],
            json!({
                "changed": {"result": "Applied", "noiseCancelingSubmode": "Indoor"},
                "restored": {"result": "Applied", "noiseCancelingSubmode": "Transport"},
            })
        );
    }

    #[test]
    fn scenario_cycles_and_restores_the_a3031_touch_tone() {
        let snapshot = scenario("A3031", &["--cycle-settings"]);
        assert_eq!(snapshot["hostDevice"], "Left");
        let cycle = &snapshot["settingsCycle"];
        assert_eq!(
            cycle["touchTone"],
            json!({
                "changed": {"result": "Applied", "touchTone": false},
                "restored": {"result": "Applied", "touchTone": true},
            })
        );
        assert!(
            cycle.get("buttonAction").is_none(),
            "the legacy A3031 driver registers no button setting"
        );
        assert!(
            cycle.get("resetButtons").is_none(),
            "the legacy A3031 driver registers no reset module"
        );
        assert_eq!(
            cycle["noiseCancelingSubmode"],
            json!({
                "changed": {"result": "Applied", "noiseCancelingSubmode": "Indoor"},
                "restored": {"result": "Applied", "noiseCancelingSubmode": "Transport"},
            })
        );
        assert_eq!(snapshot["noiseCancelingSubmode"], "Transport");
    }

    #[test]
    fn scenario_cycles_the_a3027_modes_and_restores_them() {
        let snapshot = scenario("A3027", &["--cycle-mode"]);
        assert_eq!(snapshot["soundMode"], "Normal");
        assert_eq!(
            snapshot["modeCycle"],
            json!({
                "changed": {"result": "Applied", "soundMode": "NoiseCanceling"},
                "restored": {"result": "Applied", "soundMode": "Normal"},
            })
        );
    }

    #[test]
    fn scenario_cycles_the_a3031_modes_and_restores_them() {
        let snapshot = scenario("A3031", &["--cycle-mode"]);
        assert_eq!(snapshot["soundMode"], "Normal");
        assert_eq!(
            snapshot["firmware"],
            json!({"left": "01.10", "right": "01.20"})
        );
        assert_eq!(
            snapshot["modeCycle"],
            json!({
                "changed": {"result": "Applied", "soundMode": "NoiseCanceling"},
                "restored": {"result": "Applied", "soundMode": "Normal"},
            })
        );
    }

    fn scenario(model: &str, args: &[&str]) -> Value {
        let directory = tempfile::tempdir().expect("isolated configuration");
        let database = directory.path().join("scenario.sqlite");
        let output = Command::new(env!("CARGO_BIN_EXE_openscl4-cli"))
            .args(["scenario", "--mock-model", model])
            .args(args)
            .env("OPENSCQ30_DATABASE_PATH", &database)
            .output()
            .expect("run the family scenario");

        assert!(
            output.status.success(),
            "scenario failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let snapshot: Value = serde_json::from_slice(&output.stdout).expect("scenario JSON");
        assert!(!database.exists());
        snapshot
    }
}
