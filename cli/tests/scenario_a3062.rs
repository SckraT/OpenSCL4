#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::process::Command;

    use serde_json::{Value, json};

    #[test]
    fn scenario_reads_virtual_a3062_from_the_single_battery_state() {
        let directory = tempfile::tempdir().expect("isolated configuration");
        let database = directory.path().join("scenario.sqlite");
        let output = Command::new(env!("CARGO_BIN_EXE_openscl4-cli"))
            .args(["scenario", "--mock-model", "A3062"])
            .env("OPENSCQ30_DATABASE_PATH", &database)
            .output()
            .expect("run the A3062 scenario");

        assert!(
            output.status.success(),
            "scenario failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let snapshot: Value = serde_json::from_slice(&output.stdout).expect("scenario JSON");
        assert_eq!(
            snapshot,
            json!({
                "model": "A3062",
                "firmware": {"device": "04.39"},
                "battery": {"devicePercent": 30, "charging": false},
                "soundMode": "Normal",
                // The measured state enables multipoint, so the scenario publishes
                // the masked peer list of the captured `0B 01` pages.
                "dualConnectionsPeers": [true, false],
            })
        );
        assert!(!database.exists());
    }

    #[test]
    fn scenario_confirms_the_a3062_mode_change_and_restores_the_original() {
        let output = Command::new(env!("CARGO_BIN_EXE_openscl4-cli"))
            .args(["scenario", "--mock-model", "A3062", "--cycle-mode"])
            .output()
            .expect("run the A3062 mode cycle");

        assert!(
            output.status.success(),
            "scenario cycle failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let snapshot: Value = serde_json::from_slice(&output.stdout).expect("scenario JSON");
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
    fn scenario_connects_and_disconnects_back_the_explicitly_selected_a3062_peer() {
        let output = Command::new(env!("CARGO_BIN_EXE_openscl4-cli"))
            .args([
                "scenario",
                "--mock-model",
                "A3062",
                "--cycle-peers",
                "--peer-index",
                "1",
            ])
            .output()
            .expect("run the A3062 peer cycle");

        assert!(
            output.status.success(),
            "scenario peer cycle failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let snapshot: Value = serde_json::from_slice(&output.stdout).expect("scenario JSON");
        // The captured list remembers its second peer without a connection.
        assert_eq!(snapshot["dualConnectionsPeers"], json!([true, false]));
        assert_eq!(
            snapshot["peerCycle"],
            json!({
                "peer": 1,
                "initial": [true, false],
                "afterConnect": [true, true],
                "afterDisconnect": [true, false],
                "restored": true,
            })
        );
    }

    #[test]
    fn scenario_requires_an_unambiguous_disconnected_peer() {
        let missing = Command::new(env!("CARGO_BIN_EXE_openscl4-cli"))
            .args(["scenario", "--mock-model", "A3062", "--cycle-peers"])
            .output()
            .expect("run the peer cycle without an index");
        assert!(!missing.status.success());
        assert!(String::from_utf8_lossy(&missing.stderr).contains("--peer-index"));

        let connected = Command::new(env!("CARGO_BIN_EXE_openscl4-cli"))
            .args([
                "scenario",
                "--mock-model",
                "A3062",
                "--cycle-peers",
                "--peer-index",
                "0",
            ])
            .output()
            .expect("run the peer cycle with a connected source");
        assert!(!connected.status.success());
        assert!(
            String::from_utf8_lossy(&connected.stderr).contains("already connected"),
            "unexpected error: {}",
            String::from_utf8_lossy(&connected.stderr)
        );
    }

    #[test]
    fn scenario_rejects_the_peer_cycle_for_a_model_without_the_contract() {
        // Every peer-list model now registers the shared dual-connections
        // module, so the cycle is refused for a model that publishes no
        // peer-list read and therefore has no confirmation contract at all.
        let output = Command::new(env!("CARGO_BIN_EXE_openscl4-cli"))
            .args([
                "scenario",
                "--mock-model",
                "A3947",
                "--cycle-peers",
                "--peer-index",
                "0",
            ])
            .output()
            .expect("run the A3947 peer cycle");

        assert!(
            !output.status.success(),
            "the A3947 must reject the peer actions it cannot confirm"
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("peer action has no confirmation contract"),
            "unexpected error: {stderr}"
        );
    }
}
