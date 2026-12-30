#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::process::Command;

    use openscl4_session::{CommandOutcome, SessionCommand, SessionRunner};
    use openscl4_transport::{ConnectTarget, RedactedMac};
    use openscl4_transport_mock::VirtualA3957;
    use serde_json::{Value, json};

    fn snapshot_state() -> Value {
        json!({
            "model": "A3957",
            "firmware": {"left": "03.90", "right": "03.90"},
            "battery": {"leftPercent": 90, "rightPercent": 90, "casePercent": 30},
            "soundMode": "NoiseCanceling",
            "gamingMode": false,
            "wearingDetection": true,
            "dualConnections": true,
            "dualConnectionsPeers": [true, false, false, false],
            "ambientSoundModeCycle": 3,
            "wearingTone": true,
            "lowBatteryPrompt": true,
            "ldac": false,
            "autoPowerOff": {"enabled": true, "duration": 2},
            "soundLeakCompensation": false,
            "touchTone": true,
            "limitHighVolume": {"enabled": false, "dbLimit": 90, "refreshRate": "RealTime"},
            "buttons": {
                "LeftSinglePress": [6, 6],
                "RightSinglePress": [6, 6],
                "LeftDoublePress": [2, 3],
                "RightDoublePress": [3, 3],
                "LeftTriplePress": [15, 15],
                "RightTriplePress": [15, 15],
                "LeftLongPress": [4, 4],
                "RightLongPress": [4, 4],
            },
            "twsConnected": true,
        })
    }

    #[test]
    fn scenario_reads_the_virtual_a3957_state() {
        assert_eq!(scenario(&[]), snapshot_state());
    }

    #[test]
    fn scenario_cycles_the_a3957_gaming_mode_and_restores_it() {
        let snapshot = scenario(&["--cycle-mode"]);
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
    fn scenario_applies_and_restores_every_a3957_setting() {
        let mut snapshot = scenario(&["--cycle-settings"]);
        let cycle = snapshot["settingsCycle"]
            .as_object()
            .expect("one result per setting")
            .clone();
        for setting in [
            "ambientSoundModeCycle",
            "autoPowerOff",
            "wearingDetection",
            "wearingTone",
            "lowBatteryPrompt",
            "dualConnections",
            "ldac",
            "buttonAction",
            "touchTone",
            "soundLeakCompensation",
            "limitHighVolume",
            "limitHighVolumeRefreshRate",
        ] {
            assert_eq!(
                cycle[setting]["changed"]["result"], "Applied",
                "changed {setting}"
            );
            assert_eq!(
                cycle[setting]["restored"]["result"], "Applied",
                "restored {setting}"
            );
        }
        assert_eq!(cycle.len(), 12);
        snapshot
            .as_object_mut()
            .expect("snapshot object")
            .remove("settingsCycle");
        assert_eq!(snapshot, snapshot_state());
    }

    #[test]
    fn scenario_connects_and_disconnects_back_the_explicit_a3957_peer() {
        let snapshot = scenario(&[
            "--mock-scenario",
            "multipoint",
            "--cycle-peers",
            "--peer-index",
            "2",
        ]);
        assert_eq!(
            snapshot["dualConnectionsPeers"],
            json!([true, false, false, false])
        );
        assert_eq!(
            snapshot["peerCycle"],
            json!({
                "peer": 2,
                "initial": [true, false, false, false],
                "afterConnect": [true, false, true, false],
                "afterDisconnect": [true, false, false, false],
                "restored": true,
            })
        );
    }

    #[tokio::test]
    async fn virtual_a3957_manual_strength_changes_and_restores_through_the_planner() {
        let handle = SessionRunner::start(
            VirtualA3957,
            ConnectTarget::from_mac(RedactedMac::from_octets([0; 6])),
        );
        handle
            .confirmed_view()
            .await
            .expect("confirmed virtual state");
        for requested in [3, 5] {
            // A3957 keeps its seven raw controls instead of the generic
            // extended_sound_modes structure. Applied above therefore carries
            // the strength check: it requires the complete target block.
            let CommandOutcome::Applied(state) = handle
                .dispatch(SessionCommand::SetExtendedManualNoiseCanceling(requested))
                .expect("queue the manual strength")
                .wait()
                .await
                .expect("confirm a fresh full seven-byte state")
            else {
                panic!("expected an applied manual-strength migration");
            };
            assert_eq!(
                state.sound_mode,
                Some(openscl4_session::SoundMode::NoiseCanceling)
            );
        }
        handle.close().await.expect("release the virtual link");
    }

    #[tokio::test]
    async fn virtual_a3957_reset_is_accepted_only_by_its_acknowledgement() {
        let handle = SessionRunner::start(
            VirtualA3957,
            ConnectTarget::from_mac(RedactedMac::from_octets([0; 6])),
        );
        handle
            .confirmed_view()
            .await
            .expect("confirmed virtual state");
        let outcome = handle
            .dispatch(SessionCommand::ResetButtons)
            .expect("queue button reset")
            .wait()
            .await
            .expect("device acknowledgement");
        assert!(
            matches!(outcome, CommandOutcome::Accepted(_)),
            "reset must not claim read-back Applied: {outcome:?}"
        );
        handle.close().await.expect("release the virtual link");
    }

    #[test]
    fn a_fixed_model_mock_scenario_rejects_an_explicit_model() {
        let output = Command::new(env!("CARGO_BIN_EXE_openscl4-cli"))
            .args([
                "scenario",
                "--mock-model",
                "A3062",
                "--mock-scenario",
                "one-connected-peer",
            ])
            .output()
            .expect("run the scenario with incompatible mock arguments");

        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(
            error.contains("--mock-model") && error.contains("one-connected-peer"),
            "{error}"
        );
    }

    fn scenario(args: &[&str]) -> Value {
        let directory = tempfile::tempdir().expect("isolated configuration");
        let database = directory.path().join("scenario.sqlite");
        let output = Command::new(env!("CARGO_BIN_EXE_openscl4-cli"))
            .args(["scenario", "--mock-model", "A3957"])
            .args(args)
            .env("OPENSCQ30_DATABASE_PATH", &database)
            .output()
            .expect("run the Liberty 5 scenario");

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
