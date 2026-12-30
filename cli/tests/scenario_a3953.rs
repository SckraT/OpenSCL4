#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::process::{Command, Output};

    use openscl4_session::{CommandOutcome, SessionCommand, SessionRunner};
    use openscl4_transport::{ConnectTarget, RedactedMac, TransportProvider};
    use openscl4_transport_mock::VirtualA3953;
    use serde_json::{Value, json};

    fn snapshot_state() -> Value {
        json!({
            "model": "A3953",
            "firmware": {"left": "03.23", "right": "03.23"},
            "battery": {"leftPercent": 100, "rightPercent": 100, "casePercent": 100},
            "soundMode": "Normal",
            "spatialAudio": {"enabled": false, "mode": "Music", "musicMode": "Fixed"},
            "pressSensitivity": 0,
            "wearingDetection": true,
            "dualConnections": false,
            "ambientSoundModeCycle": 3,
            "wearingTone": true,
            "ambientSoundPrompt": true,
            "lowBatteryPrompt": true,
            "ldac": false,
            "autoPowerOff": {"enabled": true, "duration": 2},
            "buttons": {
                "LeftSinglePress": [6, 6],
                "RightSinglePress": [6, 6],
                "LeftDoublePress": [4, 3],
                "RightDoublePress": [4, 3],
                "LeftTriplePress": [2, 5],
                "RightTriplePress": [3, 5],
            },
            "twsConnected": true,
        })
    }

    #[test]
    fn scenario_reads_the_virtual_a3953_state() {
        assert_eq!(scenario("A3953", &[]), snapshot_state());
    }

    #[test]
    fn scenario_cycles_the_a3953_ambient_mode_and_restores_it() {
        let snapshot = scenario("A3953", &["--cycle-mode"]);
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
    fn scenario_applies_and_restores_every_a3953_setting() {
        let mut snapshot = scenario("A3953", &["--cycle-settings"]);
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
            "spatialAudio",
            "spatialAudioContent",
            "pressSensitivity",
            "ambientSoundPrompt",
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
    fn scenario_connects_and_disconnects_back_the_explicit_a3953_peer() {
        let snapshot = scenario(
            "A3953",
            &[
                "--mock-scenario",
                "multipoint",
                "--cycle-peers",
                "--peer-index",
                "2",
            ],
        );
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

    #[test]
    fn multipoint_scenario_rejects_an_unrelated_model() {
        let output = scenario_output(
            "A3954",
            &[
                "--mock-scenario",
                "multipoint",
                "--cycle-peers",
                "--peer-index",
                "2",
            ],
        );
        assert!(!output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stderr)
                .contains("only with --mock-model A3953 or A3957")
        );
    }

    #[tokio::test]
    async fn virtual_a3953_reset_is_accepted_only_by_its_acknowledgement() {
        assert_reset(VirtualA3953).await;
    }

    async fn assert_reset(provider: impl TransportProvider) {
        let handle = SessionRunner::start(
            provider,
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

    fn scenario(model: &str, args: &[&str]) -> Value {
        let output = scenario_output(model, args);
        assert!(
            output.status.success(),
            "scenario failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).expect("scenario JSON")
    }

    fn scenario_output(model: &str, args: &[&str]) -> Output {
        let directory = tempfile::tempdir().expect("isolated configuration");
        let database = directory.path().join("scenario.sqlite");
        let output = Command::new(env!("CARGO_BIN_EXE_openscl4-cli"))
            .args(["scenario", "--mock-model", model])
            .args(args)
            .env("OPENSCQ30_DATABASE_PATH", &database)
            .output()
            .expect("run the Liberty 4 scenario");
        assert!(!database.exists());
        output
    }
}
