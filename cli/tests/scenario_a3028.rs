#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::process::Command;

    use serde_json::{Value, json};

    #[test]
    fn scenario_reads_the_virtual_a3028_reference_state() {
        assert_eq!(
            scenario("A3028", &[]),
            json!({
                "model": "A3028",
                "firmware": {"device": "02.30"},
                "battery": {"devicePercent": 100, "charging": false},
                "soundMode": "Normal",
                "noiseCancelingSubmode": "Transport",
            })
        );
    }

    #[test]
    fn scenario_reads_the_virtual_a3029_reference_state() {
        assert_eq!(
            scenario("A3029", &[]),
            json!({
                "model": "A3029",
                "firmware": {"device": "02.30"},
                "battery": {"devicePercent": 100, "charging": false},
                "soundMode": "Normal",
                "noiseCancelingSubmode": "Transport",
            })
        );
    }

    #[test]
    fn scenario_cycles_the_a3028_noise_canceling_submode_and_restores_it() {
        let snapshot = scenario("A3028", &["--cycle-settings"]);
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
    fn scenario_cycles_the_a3029_noise_canceling_submode_and_restores_it() {
        let snapshot = scenario("A3029", &["--cycle-settings"]);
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
    fn scenario_cycles_the_a3028_reference_modes_and_restores_them() {
        let snapshot = scenario("A3028", &["--cycle-mode"]);
        assert_eq!(snapshot["soundMode"], "Normal");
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
