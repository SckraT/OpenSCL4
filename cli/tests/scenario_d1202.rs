#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::process::Command;

    use serde_json::{Value, json};

    #[test]
    fn scenario_reads_the_virtual_p31i_state() {
        assert_eq!(
            scenario("D1202", &[]),
            json!({
                "model": "D1202",
                "firmware": {"left": "01.83", "right": "01.83"},
                "battery": {"leftPercent": 100, "rightPercent": 100, "casePercent": 40},
                "soundMode": "NoiseCanceling",
                "spatialAudio": {"enabled": false, "mode": "Music"},
                "autoPowerOff": {"enabled": true, "durationIndex": 2},
                "dualConnections": true,
                "ldac": false,
                "touchTone": true,
                "lowBatteryPrompt": true,
                "limitHighVolume": {"enabled": false, "dbLimit": 90, "refreshRate": "RealTime"},
                "dualConnectionsPeers": [true, false],
            })
        );
    }

    #[test]
    fn scenario_reads_the_virtual_r60i_nc_state() {
        assert_eq!(
            scenario("D1202C", &[]),
            json!({
                "model": "D1202C",
                "firmware": {"left": "04.89", "right": "04.89"},
                "battery": {"leftPercent": 100, "rightPercent": 100, "casePercent": 100},
                "soundMode": "NoiseCanceling",
                "spatialAudio": {"enabled": false, "mode": "Music"},
                "autoPowerOff": {"enabled": true, "durationIndex": 3},
                "dualConnections": true,
                "ldac": false,
                "touchTone": true,
                "lowBatteryPrompt": true,
                "limitHighVolume": {"enabled": false, "dbLimit": 95, "refreshRate": "RealTime"},
                "dualConnectionsPeers": [true, false],
            })
        );
    }

    #[test]
    fn scenario_cycles_the_p31i_ambient_mode_and_restores_it() {
        let snapshot = scenario("D1202", &["--cycle-mode"]);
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
    fn scenario_cycles_the_r60i_nc_ambient_mode_and_restores_it() {
        let snapshot = scenario("D1202C", &["--cycle-mode"]);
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
    fn scenario_cycles_the_p31i_settings_and_restores_them() {
        assert_settings_cycle("D1202");
    }

    #[test]
    fn scenario_cycles_the_r60i_nc_settings_and_restores_them() {
        assert_settings_cycle("D1202C");
    }

    #[test]
    fn scenario_connects_and_disconnects_back_the_p31i_peer() {
        assert_peer_cycle("D1202");
    }

    #[test]
    fn scenario_connects_and_disconnects_back_the_r60i_nc_peer() {
        assert_peer_cycle("D1202C");
    }

    /// The reversible read-back settings cycle.
    fn assert_settings_cycle(model: &str) {
        let mut snapshot = scenario(model, &["--cycle-settings"]);
        let cycle = snapshot["settingsCycle"]
            .as_object()
            .expect("one result per setting")
            .clone();
        for setting in [
            "touchTone",
            "buttonAction",
            "spatialAudio",
            "spatialAudioMode",
            "dualConnections",
            "lowBatteryPrompt",
            "ldac",
            "autoPowerOff",
            "limitHighVolume",
            "limitHighVolumeRefreshRate",
        ] {
            assert_eq!(
                cycle[setting]["changed"]["result"], "Applied",
                "{model} changed {setting}"
            );
            assert_eq!(
                cycle[setting]["restored"]["result"], "Applied",
                "{model} restored {setting}"
            );
        }
        assert!(
            !cycle.contains_key("resetButtons"),
            "{model}: only explicit reset may reset buttons"
        );
        assert_eq!(cycle.len(), 10, "{model} reversible setting count");
        // The cycle restores every setting, so the published snapshot matches a
        // read-only run.
        snapshot
            .as_object_mut()
            .expect("snapshot object")
            .remove("settingsCycle");
        assert_eq!(snapshot, scenario(model, &[]));
    }

    #[test]
    fn scenario_resets_d1202_family_buttons_only_by_explicit_request() {
        for model in ["D1202", "D1202C"] {
            let report = scenario(model, &["--reset-buttons"]);
            assert_eq!(report["resetButtons"], json!({"result": "Accepted"}));
            assert!(report.get("settingsCycle").is_none());
        }
    }

    /// Connects and disconnects back the remembered peer at index 1.
    fn assert_peer_cycle(model: &str) {
        let snapshot = scenario(model, &["--cycle-peers", "--peer-index", "1"]);
        assert_eq!(snapshot["dualConnectionsPeers"], json!([true, false]));
        assert_eq!(
            snapshot["peerCycle"],
            json!({
                "peer": 1,
                "initial": [true, false],
                "afterConnect": [true, true],
                "afterDisconnect": [true, false],
                "restored": true,
            }),
            "{model} peer cycle"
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
