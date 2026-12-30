#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::process::Command;

    use serde_json::{Value, json};

    #[test]
    fn scenario_reads_the_virtual_a3004_reference_state() {
        assert_eq!(
            scenario("A3004", &[]),
            json!({
                "model": "A3004",
                "firmware": {"device": "00.26"},
                "battery": {"devicePercent": 80, "charging": false},
                "soundMode": "NoiseCanceling",
            })
        );
    }

    #[test]
    fn scenario_reads_the_virtual_a3005_reference_state() {
        assert_eq!(
            scenario("A3005", &[]),
            json!({
                "model": "A3005",
                "firmware": {"device": "01.21"},
                "battery": {"devicePercent": 80, "charging": false},
                "dualConnections": true,
                // The virtual device replays the two fixed `0B 01` pages; the
                // published list keeps only the masked connection states.
                "dualConnectionsPeers": [true, false, false],
            })
        );
    }

    #[test]
    fn scenario_reads_the_virtual_a3033_reference_state() {
        assert_eq!(
            scenario("A3033", &[]),
            json!({
                "model": "A3033",
                "firmware": {"device": "01.21"},
                "battery": {"devicePercent": 80, "charging": false},
                "wearingDetection": true,
            })
        );
    }

    #[test]
    fn scenario_cycles_the_a3004_reference_mode_and_restores_it() {
        let snapshot = scenario("A3004", &["--cycle-mode"]);
        assert_eq!(snapshot["soundMode"], "NoiseCanceling");
        assert_eq!(
            snapshot["modeCycle"],
            json!({
                "changed": {"result": "Applied", "soundMode": "Normal"},
                "restored": {"result": "Applied", "soundMode": "NoiseCanceling"},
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
