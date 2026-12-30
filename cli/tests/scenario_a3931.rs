#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::process::Command;

    use serde_json::{Value, json};

    #[test]
    fn scenario_reads_the_virtual_a3931_reference_state() {
        assert_eq!(
            scenario("A3931", &[]),
            json!({
                "model": "A3931",
                "firmware": {"left": "00.00", "right": "00.00"},
                "battery": {"leftPercent": 0, "rightPercent": 0},
                "soundMode": "NoiseCanceling",
                "noiseCancelingSubmode": "Transport",
                "transparencySubmode": "VocalMode",
            })
        );
    }

    #[test]
    fn scenario_reads_the_virtual_a3935_reference_state() {
        assert_eq!(
            scenario("A3935", &[]),
            json!({
                "model": "A3935",
                "firmware": {"left": "00.00", "right": "00.00"},
                "battery": {"leftPercent": 0, "rightPercent": 0},
                "soundMode": "NoiseCanceling",
                "noiseCancelingSubmode": "Transport",
                "transparencySubmode": "VocalMode",
            })
        );
    }

    #[test]
    fn scenario_cycles_the_a3931_ambient_mode_and_restores_it() {
        let snapshot = scenario("A3931", &["--cycle-mode"]);
        assert_eq!(snapshot["soundMode"], "NoiseCanceling");
        assert_eq!(
            snapshot["modeCycle"],
            json!({
                "changed": {"result": "Applied", "soundMode": "Normal"},
                "restored": {"result": "Applied", "soundMode": "NoiseCanceling"},
            })
        );
    }

    #[test]
    fn scenario_skips_the_disabled_button_in_the_settings_cycle() {
        // The reference state reports every button disabled. Enabling one is the
        // legacy two-frame sequence and has no reversible one-command disable,
        // so the cycle reports the button as unavailable and leaves it
        // unchanged; the irreversible reset is not part of the settings cycle.
        let snapshot = scenario("A3931", &["--cycle-settings"]);
        assert_eq!(
            snapshot["settingsCycle"],
            json!({
                "noiseCancelingSubmode": {
                    "changed": {"result": "Applied", "noiseCancelingSubmode": "Outdoor"},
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
                    "result": "Unavailable",
                    "reason": "the reported button is disabled and enabling it is not reversible with one session command",
                },
            })
        );
        assert_eq!(
            snapshot["settingsCycle"].get("resetButtons"),
            None,
            "the irreversible reset is only performed by --reset-buttons"
        );
    }

    #[test]
    fn scenario_resets_buttons_only_through_the_explicit_flag() {
        // The reset has no readable post-reset value and is irreversible, so it
        // is accepted only from the device acknowledgement of a separate
        // --reset-buttons invocation.
        let snapshot = scenario("A3931", &["--reset-buttons"]);
        assert_eq!(snapshot["resetButtons"], json!({"result": "Accepted"}));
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
