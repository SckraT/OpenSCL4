#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::process::Command;

    use serde_json::{Value, json};

    #[test]
    fn scenario_reads_the_virtual_a3933_reference_state() {
        assert_eq!(
            scenario("A3933", &[]),
            json!({
                "model": "A3933",
                "firmware": {"left": "00.00", "right": "00.00"},
                "battery": {"leftPercent": 0, "rightPercent": 0, "casePercent": 0},
                "soundMode": "NoiseCanceling",
                "noiseCancelingSubmode": "Transport",
                "transparencySubmode": "VocalMode",
                "gamingMode": false,
                "wearingDetection": false,
                "ambientCycle": {
                    "shared": {"noiseCanceling": true, "transparency": true, "normal": true},
                },
            })
        );
    }

    #[test]
    fn scenario_reads_the_virtual_a3939_reference_state() {
        assert_eq!(
            scenario("A3939", &[]),
            json!({
                "model": "A3939",
                "firmware": {"left": "00.00", "right": "00.00"},
                "battery": {"leftPercent": 0, "rightPercent": 0, "casePercent": 0},
                "soundMode": "NoiseCanceling",
                "noiseCancelingSubmode": "Transport",
                "transparencySubmode": "VocalMode",
                "gamingMode": false,
                "wearingDetection": false,
                "ambientCycle": {
                    "shared": {"noiseCanceling": true, "transparency": true, "normal": true},
                },
            })
        );
    }

    #[test]
    fn scenario_cycles_the_a3933_gaming_mode_and_restores_it() {
        let snapshot = scenario("A3933", &["--cycle-mode"]);
        assert_eq!(snapshot["gamingMode"], false);
        assert_eq!(
            snapshot["modeCycle"],
            json!({
                "changed": {"result": "Applied", "gamingMode": true},
                "restored": {"result": "Applied", "gamingMode": false},
            })
        );
    }

    #[test]
    fn scenario_cycles_the_settings_and_restores_them() {
        // The A3933 reports every button enabled, so the cycle writes and
        // restores the touch tone and one button action. Each write is confirmed
        // by a fresh state response; the irreversible reset is not part of the
        // settings cycle.
        let snapshot = scenario("A3933", &["--cycle-settings"]);
        assert_eq!(
            snapshot["settingsCycle"],
            json!({
                "noiseCancelingSubmode": {
                    "changed": {"result": "Applied", "noiseCancelingSubmode": "Indoor"},
                    "restored": {"result": "Applied", "noiseCancelingSubmode": "Transport"},
                },
                "transparencySubmode": {
                    "changed": {"result": "Applied", "transparencySubmode": "FullyTransparent"},
                    "restored": {"result": "Applied", "transparencySubmode": "VocalMode"},
                },
                "touchTone": {
                    "changed": {"result": "Applied", "touchTone": true},
                    "restored": {"result": "Applied", "touchTone": false},
                },
                "buttonAction": {
                    "changed": {
                        "result": "Applied",
                        "button": "Left",
                        "gesture": "Double",
                        "action": 2,
                    },
                    "restored": {
                        "result": "Applied",
                        "button": "Left",
                        "gesture": "Double",
                        "action": 0,
                    },
                },
            })
        );
        assert_eq!(snapshot["wearingDetection"], false);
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
