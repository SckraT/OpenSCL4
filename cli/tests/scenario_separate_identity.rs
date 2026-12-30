#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::process::Command;

    use serde_json::{Value, json};

    #[test]
    fn scenario_reads_the_captured_a3909_state() {
        assert_eq!(
            scenario("A3909", &[]),
            json!({
                "model": "A3909",
                "firmware": {"left": "01.28", "right": "01.28"},
                "battery": {"leftPercent": null, "rightPercent": 100},
            })
        );
    }

    #[test]
    fn scenario_reads_the_derived_a3926_state() {
        assert_eq!(
            scenario("A3926", &[]),
            json!({
                "model": "A3926",
                "firmware": {"left": "01.60", "right": "01.60"},
                "battery": {"leftPercent": 60, "rightPercent": 80},
            })
        );
    }

    #[test]
    fn scenario_reads_the_derived_a3930_state_and_ambient_mode() {
        assert_eq!(
            scenario("A3930", &[]),
            json!({
                "model": "A3930",
                "firmware": {"left": "01.70", "right": "01.70"},
                "battery": {"leftPercent": 80, "rightPercent": 100},
                "soundMode": "Normal",
                "ldac": false,
            })
        );
    }

    #[test]
    fn scenario_reads_the_derived_a3951_state_and_ldac_flag() {
        assert_eq!(
            scenario("A3951", &[]),
            json!({
                "model": "A3951",
                "firmware": {"left": "01.80", "right": "01.80"},
                "battery": {"leftPercent": 100, "rightPercent": 40},
                "soundMode": "Normal",
                "noiseCancelingSubmode": "Transport",
                "transparencySubmode": "VocalMode",
                "ldac": true,
                "wearingDetection": true,
            })
        );
    }

    #[test]
    fn scenario_cycles_the_a3951_settings_and_restores_them() {
        // The A3951 cycle covers the two flags the legacy registration writes
        // besides the button action: touch tone and wearing detection, plus the
        // LDAC flag confirmed by the dedicated `01 7F` read. Its registered
        // noise-canceling and transparency sub-modes are now selectable through
        // the shared session commands, so the cycle also changes and restores
        // them. The irreversible reset is not part of the settings cycle.
        let snapshot = scenario("A3951", &["--cycle-settings"]);
        assert_eq!(
            snapshot["settingsCycle"],
            json!({
                "touchTone": {
                    "changed": {"result": "Applied", "touchTone": true},
                    "restored": {"result": "Applied", "touchTone": false},
                },
                "wearingDetection": {
                    "changed": {"result": "Applied", "wearingDetection": false},
                    "restored": {"result": "Applied", "wearingDetection": true},
                },
                "ldac": {
                    "changed": {"result": "Applied", "ldac": false},
                    "restored": {"result": "Applied", "ldac": true},
                },
                "noiseCancelingSubmode": {
                    "changed": {"result": "Applied", "noiseCancelingSubmode": "Indoor"},
                    "restored": {"result": "Applied", "noiseCancelingSubmode": "Transport"},
                },
                "transparencySubmode": {
                    "changed": {"result": "Applied", "transparencySubmode": "FullyTransparent"},
                    "restored": {"result": "Applied", "transparencySubmode": "VocalMode"},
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
        // The reported state after the cycle is the restored one.
        assert_eq!(snapshot["ldac"], true);
        assert_eq!(snapshot["wearingDetection"], true);
    }

    #[test]
    fn scenario_cycles_the_a3930_normal_and_transparency_modes() {
        let snapshot = scenario("A3930", &["--cycle-mode"]);
        assert_eq!(snapshot["soundMode"], "Normal");
        assert_eq!(
            snapshot["modeCycle"],
            json!({
                "changed": {"result": "Applied", "soundMode": "Transparency"},
                "restored": {"result": "Applied", "soundMode": "Normal"},
            })
        );
    }

    #[test]
    fn scenario_cycles_the_a3951_normal_and_noise_canceling_modes() {
        let snapshot = scenario("A3951", &["--cycle-mode"]);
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
    fn scenario_rejects_a_mode_cycle_without_a_sound_mode() {
        let output = run_scenario("A3909", &["--cycle-mode"]);
        assert!(!output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("read-only"),
            "stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn scenario(model: &str, args: &[&str]) -> Value {
        let output = run_scenario(model, args);
        assert!(
            output.status.success(),
            "scenario failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).expect("scenario JSON")
    }

    fn run_scenario(model: &str, args: &[&str]) -> std::process::Output {
        let directory = tempfile::tempdir().expect("isolated configuration");
        let database = directory.path().join("scenario.sqlite");
        let output = Command::new(env!("CARGO_BIN_EXE_openscl4-cli"))
            .args(["scenario", "--mock-model", model])
            .args(args)
            .env("OPENSCQ30_DATABASE_PATH", &database)
            .output()
            .expect("run the family scenario");
        assert!(
            !database.exists(),
            "the scenario must not create a database"
        );
        output
    }
}
