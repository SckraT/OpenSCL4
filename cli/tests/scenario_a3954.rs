#![forbid(unsafe_code)]

#[cfg(test)]
#[path = "scenario_a3954/disconnect.rs"]
mod disconnect;

#[cfg(test)]
mod tests {
    use std::{process::Command, time::Duration};

    use openscl4_session::{ConnectionState, SessionEvent, SessionRunner};
    use openscl4_transport::{ConnectTarget, RedactedMac};
    use openscl4_transport_mock::VirtualSoundcoreDevice;
    use tokio::time::timeout;

    use serde_json::{Value, json};

    /// The state the virtual Liberty 4 Pro serves from
    /// `core/data/a3954-state.bin`.
    fn snapshot_state() -> Value {
        json!({
            "model": "A3954",
            "firmware": {"left": "04.29", "right": "04.29", "case": "01.58"},
            "battery": {"leftPercent": 96, "rightPercent": 98, "casePercent": 100},
            "soundMode": "NoiseCanceling",
            "twsConnected": true,
            "equalizer": {
                "presetId": 65278,
                "volumeAdjustments": [18, 8, 0, 0, 0, 0, 0, 0, 0, 0],
            },
            "autoPowerOff": {"enabled": true, "duration": 2},
            "caseFeatures": {
                "atmospheric": false,
                "remoteCamera": false,
                "findDevice": true,
                "caseSpatialAudio": false,
            },
            "spatialAudio": {"enabled": false, "mode": "Music", "musicMode": "Fixed"},
            "soundLeakCompensation": false,
            "easyChat": {"enabled": false, "waitTimeSeconds": 5},
            "airPressureAtm": "0.98",
            "caseLanguage": "English",
            "dualConnections": true,
            "dualConnectionsPeers": [true, true, false, false],
            "ambientSoundModeCycle": 3,
            "limitHighVolume": {"enabled": false, "dbLimit": 90, "refreshRate": "RealTime"},
            "lowBatteryPrompt": true,
            "ldac": true,
            "wearingDetection": false,
            "buttons": {
                "LeftSinglePress": [6, 6],
                "RightSinglePress": [6, 6],
                "LeftDoublePress": [2, 3],
                "RightDoublePress": [3, 3],
                "LeftTriplePress": [15, 15],
                "RightTriplePress": [15, 15],
                "LeftLongPress": [4, 4],
                "RightLongPress": [4, 4],
                "LeftSlideUp": [0, 0],
                "RightSlideUp": [0, 0],
                "LeftSlideDown": [1, 1],
                "RightSlideDown": [1, 1],
            },
        })
    }

    #[test]
    fn scenario_reads_virtual_a3954() {
        let directory = tempfile::tempdir().expect("create isolated configuration directory");
        let database = directory.path().join("scenario.sqlite");
        let output = Command::new(env!("CARGO_BIN_EXE_openscl4-cli"))
            .arg("scenario")
            .env("OPENSCQ30_DATABASE_PATH", &database)
            .output()
            .expect("run the CLI scenario");

        assert!(
            output.status.success(),
            "scenario failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let snapshot: Value =
            serde_json::from_slice(&output.stdout).expect("scenario snapshot JSON");
        assert_eq!(snapshot, snapshot_state());
        assert!(
            !database.exists(),
            "scenario should leave the legacy database untouched"
        );
    }

    #[test]
    fn scenario_applies_and_restores_the_sound_mode() {
        let output = Command::new(env!("CARGO_BIN_EXE_openscl4-cli"))
            .args(["scenario", "--cycle-mode"])
            .output()
            .expect("run the CLI mode cycle");

        assert!(
            output.status.success(),
            "scenario mode cycle failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let snapshot: Value =
            serde_json::from_slice(&output.stdout).expect("scenario snapshot JSON");
        assert_eq!(snapshot["soundMode"], "NoiseCanceling");
        assert_eq!(
            snapshot["modeCycle"],
            json!({
                "changed": {"result": "Applied", "soundMode": "Normal", "position": 6},
                "restored": {"result": "Applied", "soundMode": "NoiseCanceling", "position": 11},
            })
        );
    }

    #[test]
    fn scenario_applies_and_restores_the_parity_settings() {
        let output = Command::new(env!("CARGO_BIN_EXE_openscl4-cli"))
            .args(["scenario", "--cycle-settings"])
            .output()
            .expect("run the CLI settings cycle");

        assert!(
            output.status.success(),
            "scenario settings cycle failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let snapshot: Value =
            serde_json::from_slice(&output.stdout).expect("scenario snapshot JSON");
        let cycle = snapshot["settingsCycle"]
            .as_object()
            .expect("the settings cycle reports one entry per setting");
        for setting in [
            "caseFeatures",
            "spatialAudio",
            "spatialAudioTracking",
            "buttonAction",
            "dualConnections",
            "soundLeakCompensation",
            "autoPowerOff",
            "caseLanguage",
            "easyChat",
            "easyChatWaitTime",
            "ambientSoundModeCycle",
            "limitHighVolume",
            "limitHighVolumeRefreshRate",
            "lowBatteryPrompt",
            "wearingDetection",
            "ldac",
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
        assert_eq!(cycle.len(), 16);
        // The restored snapshot keeps every measured value.
        for (key, value) in snapshot_state().as_object().expect("object").iter() {
            assert_eq!(&snapshot[key], value, "restored {key}");
        }
    }

    #[test]
    fn scenario_requires_separate_invocations_for_peer_and_settings_cycles() {
        let output = run(&[
            "scenario",
            "--cycle-settings",
            "--cycle-peers",
            "--peer-index",
            "0",
        ]);
        assert_eq!(output.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&output.stderr).contains("cannot be used with"));
    }

    #[test]
    fn scenario_connects_and_disconnects_back_the_explicitly_selected_a3954_peer() {
        let output = run(&[
            "scenario",
            "--mock-scenario",
            "one-connected-peer",
            "--cycle-peers",
            "--peer-index",
            "2",
        ]);

        assert!(
            output.status.success(),
            "scenario peer cycle failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let snapshot: Value = serde_json::from_slice(&output.stdout).expect("scenario JSON");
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
    fn scenario_reports_an_unknown_identity_as_read_only_without_payloads() {
        let output = run(&["scenario", "--mock-scenario", "unknown-identity"]);
        assert!(
            output.status.success(),
            "read-only scenario failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let snapshot: Value =
            serde_json::from_slice(&output.stdout).expect("scenario snapshot JSON");
        assert_eq!(
            snapshot,
            json!({"model": null, "readOnly": true, "reason": "unknownIdentity"})
        );
        let stdout = String::from_utf8_lossy(&output.stdout).to_ascii_lowercase();
        assert!(!stdout.contains("unknown00000"));
        assert!(!stdout.contains("9999"));
    }

    #[test]
    fn scenario_reports_incompatible_firmware_as_read_only() {
        let output = run(&["scenario", "--mock-scenario", "incompatible-state"]);
        assert!(
            output.status.success(),
            "read-only scenario failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let snapshot: Value =
            serde_json::from_slice(&output.stdout).expect("scenario snapshot JSON");
        assert_eq!(
            snapshot,
            json!({
                "model": "A3954",
                "readOnly": true,
                "reason": "incompatibleState",
            })
        );
    }

    #[test]
    fn scenario_cycle_mode_is_rejected_before_writing_for_a_read_only_device() {
        let output = run(&[
            "scenario",
            "--mock-scenario",
            "unknown-identity",
            "--cycle-mode",
        ]);
        assert!(!output.status.success());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("read-only"),
            "expected a read-only rejection, got: {stderr}"
        );
        assert!(output.stdout.is_empty(), "a rejected cycle printed output");
    }

    #[test]
    fn scenario_settings_cycle_is_rejected_for_a_model_without_the_settings() {
        let output = run(&["scenario", "--mock-model", "A3004", "--cycle-settings"]);
        assert!(!output.status.success());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("A3954"),
            "expected an A3954-only rejection, got: {stderr}"
        );
        assert!(output.stdout.is_empty(), "a rejected cycle printed output");
    }

    fn run(args: &[&str]) -> std::process::Output {
        let directory = tempfile::tempdir().expect("isolated configuration");
        let database = directory.path().join("scenario.sqlite");
        Command::new(env!("CARGO_BIN_EXE_openscl4-cli"))
            .args(args)
            .env("OPENSCQ30_DATABASE_PATH", &database)
            .output()
            .expect("run the CLI scenario")
    }

    #[tokio::test]
    async fn scenario_closes_the_session_and_notifies_other_handles() {
        let target = ConnectTarget {
            mac: RedactedMac::from_octets([0; 6]),
            service: None,
        };
        let handle = SessionRunner::start(VirtualSoundcoreDevice, target);
        let observer = handle.clone();
        let mut events = observer.events();
        let confirmed = observer
            .confirmed_view()
            .await
            .expect("read the confirmed state");

        handle.close().await.expect("release the virtual link");

        let terminal = observer.subscribe().borrow().clone();
        assert_eq!(terminal.connection, ConnectionState::Closed);
        assert!(terminal.revision > confirmed.revision);
        let closed_event = timeout(Duration::from_secs(5), async {
            loop {
                match events.recv().await.expect("receive a session event") {
                    SessionEvent::ViewChanged(view)
                        if view.connection == ConnectionState::Closed =>
                    {
                        break view;
                    }
                    _ => {}
                }
            }
        })
        .await
        .expect("receive the close notification");
        assert_eq!(closed_event, terminal);
    }
}
