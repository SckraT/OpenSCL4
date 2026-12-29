//! Wave-3 managed groups on the command line: the packed A3035/A3040/A3062
//! sound-mode sub-modes, the D1202 family block and the settings that already
//! existed in the catalog without a module-surface test.
//!
//! Each model opens its own virtual responder, so every expected value is the
//! one `core/data` records for that model. The rows come from the shared catalog
//! the desktop pilot reads through, so this is the same availability rule both
//! clients use.

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::process::Command;

    use serde_json::{Value, json};
    use tempfile::tempdir;

    const A3035: &str = "SoundcoreA3035";
    const A3040: &str = "SoundcoreA3040";
    const A3062: &str = "SoundcoreA3062";
    const A3330: &str = "SoundcoreA3330";
    const A3388: &str = "SoundcoreA3388";
    const A3947: &str = "SoundcoreA3947";
    const A3954: &str = "SoundcoreA3954";
    const D1202: &str = "SoundcoreD1202";
    const D1202C: &str = "SoundcoreD1202C";

    fn cli(dir: &Path) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_openscl4-cli"));
        cmd.env("XDG_CONFIG_HOME", dir);
        cmd.env("APPDATA", dir);
        cmd.env("LOCALAPPDATA", dir);
        cmd.env("OPENSCQ30_DATABASE_PATH", dir.join("database.sqlite"));
        cmd
    }

    fn run(dir: &Path, args: &[&str]) -> std::process::Output {
        cli(dir).args(args).output().expect("run the CLI")
    }

    fn add_demo(dir: &Path, model: &str) -> String {
        let mac = match model {
            A3035 => "00:00:00:00:00:31",
            A3040 => "00:00:00:00:00:32",
            A3062 => "00:00:00:00:00:33",
            A3330 => "00:00:00:00:00:34",
            A3388 => "00:00:00:00:00:35",
            A3947 => "00:00:00:00:00:38",
            A3954 => "00:00:00:00:00:00",
            D1202 => "00:00:00:00:00:36",
            D1202C => "00:00:00:00:00:37",
            _ => panic!("the test has no address for {model}"),
        };
        let output = run(
            dir,
            &[
                "paired-devices",
                "add",
                "--mac-address",
                mac,
                "--model",
                model,
                "--demo",
            ],
        );
        assert!(
            output.status.success(),
            "pairing {model} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        mac.to_owned()
    }

    fn list_settings(dir: &Path, mac: &str) -> Value {
        let output = run(
            dir,
            &[
                "device",
                "--mac-address",
                mac,
                "list-settings",
                "--json",
                "--no-categories",
            ],
        );
        assert!(
            output.status.success(),
            "list-settings failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).expect("list-settings is JSON")
    }

    fn get(dir: &Path, mac: &str, setting_id: &str) -> Value {
        let output = run(
            dir,
            &[
                "device",
                "--mac-address",
                mac,
                "setting",
                "--json",
                "--get",
                setting_id,
            ],
        );
        assert!(
            output.status.success(),
            "--get {setting_id} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let values: Value = serde_json::from_slice(&output.stdout).expect("--get --json is JSON");
        values
            .as_array()
            .and_then(|values| values.first())
            .map(|reported| reported["value"]["value"].clone())
            .expect("one reported value")
    }

    /// Runs one `setting --json` invocation with writes and reads, asserts every
    /// write was confirmed and returns the reported values in read order.
    fn write_and_read_back(dir: &Path, mac: &str, writes: &[&str], reads: &[&str]) -> Vec<Value> {
        let mut args = vec!["device", "--mac-address", mac, "setting", "--json"];
        for write in writes {
            args.push("--set");
            args.push(write);
        }
        for read in reads {
            args.push("--get");
            args.push(read);
        }
        let output = run(dir, &args);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.success(),
            "the settings cycle failed: {stderr}"
        );
        for write in writes {
            let id = write.split('=').next().expect("a setting id");
            assert!(
                stderr.contains(&format!("{id}: applied (")),
                "{id} was not confirmed: {stderr}"
            );
        }
        let values: Value = serde_json::from_slice(&output.stdout).expect("the reads are JSON");
        values
            .as_array()
            .expect("one reported value per read")
            .clone()
    }

    fn assert_reported(values: &[Value], expected: &[Value]) {
        assert_eq!(expected.len(), values.len(), "one reported value per read");
        for (index, value) in expected.iter().enumerate() {
            assert_eq!(&values[index]["value"]["value"], value, "read {index}");
        }
    }

    #[test]
    fn the_packed_families_list_their_confirmed_sub_modes() {
        let dir = tempdir().expect("temporary directory");
        let cases: &[(&str, &[(&str, Value)])] = &[
            (
                A3035,
                &[
                    ("manualNoiseCanceling", json!(5)),
                    ("adaptiveNoiseCanceling", json!("1/5")),
                    ("noiseCancelingMode", json!("Custom")),
                    ("manualTransparency", json!(5)),
                    ("windNoiseSuppression", json!(true)),
                    ("singlePress", json!("AmbientSoundMode")),
                    ("autoPlayPause", json!(true)),
                ],
            ),
            (
                A3040,
                &[
                    ("manualNoiseCanceling", json!(5)),
                    ("noiseCancelingMode", json!("Adaptive")),
                    ("transparencyMode", json!("TalkMode")),
                    ("manualTransparency", json!(5)),
                    ("windNoiseSuppression", json!(false)),
                    ("singlePress", json!("AmbientSoundMode")),
                ],
            ),
            (
                A3062,
                &[
                    ("manualNoiseCanceling", json!(5)),
                    ("adaptiveNoiseCanceling", json!("1/5")),
                    ("noiseCancelingMode", json!("Adaptive")),
                    ("manualTransparency", json!(5)),
                    ("windNoiseSuppression", json!(false)),
                    ("singlePress", json!("AmbientSoundMode")),
                    ("dolbyAudio", json!(false)),
                    ("sideTone", json!(true)),
                ],
            ),
        ];
        for (model, expected) in cases {
            let mac = add_demo(dir.path(), model);
            let settings = list_settings(dir.path(), &mac);
            let ids = settings.as_object().expect("no-categories is an object");
            for (setting, value) in *expected {
                assert!(
                    ids.contains_key(*setting),
                    "{model} lists {setting}: {:?}",
                    ids.keys().collect::<Vec<_>>()
                );
                assert_eq!(&get(dir.path(), &mac, setting), value, "{model} {setting}");
            }
        }
    }

    #[test]
    fn the_d1202_family_lists_its_confirmed_block() {
        let dir = tempdir().expect("temporary directory");
        let cases: &[(&str, &[(&str, Value)])] = &[
            (
                D1202,
                &[
                    ("manualNoiseCanceling", json!(5)),
                    ("adaptiveNoiseCanceling", json!("Weak")),
                    ("noiseCancelingMode", json!("Manual")),
                    ("transparencyMode", json!("FullyTransparent")),
                    ("windNoiseSuppression", json!(false)),
                    ("multiSceneNoiseCanceling", json!("Transport")),
                    ("realTimeAdaptiveNoiseCanceling", json!(false)),
                    ("spatialAudio", json!(false)),
                    ("spatialAudioMode", json!("Music")),
                ],
            ),
            (
                D1202C,
                &[
                    ("manualNoiseCanceling", json!(4)),
                    ("adaptiveNoiseCanceling", json!("Moderate")),
                    ("noiseCancelingMode", json!("Manual")),
                    ("transparencyMode", json!("VocalMode")),
                    ("windNoiseSuppression", json!(true)),
                    ("multiSceneNoiseCanceling", json!("Transport")),
                    ("realTimeAdaptiveNoiseCanceling", json!(false)),
                    ("spatialAudio", json!(false)),
                    ("spatialAudioMode", json!("Music")),
                ],
            ),
        ];
        for (model, expected) in cases {
            let mac = add_demo(dir.path(), model);
            let settings = list_settings(dir.path(), &mac);
            let ids = settings.as_object().expect("no-categories is an object");
            for (setting, value) in *expected {
                assert!(
                    ids.contains_key(*setting),
                    "{model} lists {setting}: {:?}",
                    ids.keys().collect::<Vec<_>>()
                );
                assert_eq!(&get(dir.path(), &mac, setting), value, "{model} {setting}");
            }
        }
    }

    #[test]
    fn a_packed_family_write_is_confirmed_by_a_fresh_read() {
        let dir = tempdir().expect("temporary directory");
        let cases: &[(&str, &[&str], &[Value])] = &[
            (
                A3035,
                &[
                    "manualNoiseCanceling=3",
                    "windNoiseSuppression=false",
                    "noiseCancelingMode=Adaptive",
                    "manualTransparency=2",
                ],
                &[json!(3), json!(false), json!("Adaptive"), json!(2)],
            ),
            (
                A3040,
                &[
                    "manualNoiseCanceling=2",
                    "windNoiseSuppression=true",
                    "transparencyMode=Manual",
                    "noiseCancelingMode=Manual",
                ],
                &[json!(2), json!(true), json!("Manual"), json!("Manual")],
            ),
            (
                A3062,
                &[
                    "manualNoiseCanceling=4",
                    "windNoiseSuppression=true",
                    "manualTransparency=3",
                    "sideTone=false",
                    "dolbyAudio=true",
                ],
                &[json!(4), json!(true), json!(3), json!(false), json!(true)],
            ),
            (A3947, &["autoPlayPause=true"], &[json!(true)]),
            (A3035, &["autoPlayPause=false"], &[json!(false)]),
            (A3330, &["touchTone=false"], &[json!(false)]),
            (A3388, &["touchTone=false"], &[json!(false)]),
        ];
        for (model, writes, reads) in cases {
            let mac = add_demo(dir.path(), model);
            let ids: Vec<&str> = writes
                .iter()
                .map(|write| write.split('=').next().expect("a setting id"))
                .collect();
            let values = write_and_read_back(dir.path(), &mac, writes, &ids);
            assert_reported(&values, reads);
        }
    }

    #[test]
    fn a_d1202_family_write_is_confirmed_by_a_fresh_read() {
        let dir = tempdir().expect("temporary directory");
        let cases: &[(&str, &[&str], &[Value])] = &[
            (
                D1202,
                &[
                    "manualNoiseCanceling=2",
                    "realTimeAdaptiveNoiseCanceling=true",
                    "multiSceneNoiseCanceling=Indoor",
                    "transparencyMode=VocalMode",
                    "noiseCancelingMode=MultiScene",
                    "windNoiseSuppression=true",
                    "spatialAudioMode=Movie",
                ],
                &[
                    json!(2),
                    json!(true),
                    json!("Indoor"),
                    json!("VocalMode"),
                    json!("MultiScene"),
                    json!(true),
                    json!("Movie"),
                ],
            ),
            (
                D1202C,
                &[
                    "manualNoiseCanceling=3",
                    "realTimeAdaptiveNoiseCanceling=true",
                    "multiSceneNoiseCanceling=Outdoor",
                    "transparencyMode=FullyTransparent",
                    "noiseCancelingMode=Adaptive",
                    "windNoiseSuppression=false",
                    "spatialAudioMode=Gaming",
                ],
                &[
                    json!(3),
                    json!(true),
                    json!("Outdoor"),
                    json!("FullyTransparent"),
                    json!("Adaptive"),
                    json!(false),
                    json!("Gaming"),
                ],
            ),
        ];
        for (model, writes, reads) in cases {
            let mac = add_demo(dir.path(), model);
            let ids: Vec<&str> = writes
                .iter()
                .map(|write| write.split('=').next().expect("a setting id"))
                .collect();
            let values = write_and_read_back(dir.path(), &mac, writes, &ids);
            assert_reported(&values, reads);
        }
    }

    /// The restored A3954 shared-catalog rows: airplane mode, wind-noise
    /// suppression and the read-only wind-noise detection bit. The writes are
    /// confirmed by fresh state; detection stays at its reported value.
    #[test]
    fn the_a3954_airplane_and_wind_rows_are_in_the_shared_catalog() {
        let dir = tempdir().expect("temporary directory");
        let mac = add_demo(dir.path(), A3954);
        let settings = list_settings(dir.path(), &mac);
        let ids = settings.as_object().expect("no-categories is an object");
        for id in ["airplaneMode", "windNoiseSuppression", "windNoiseDetected"] {
            assert!(ids.contains_key(id), "A3954 lists {id}");
        }
        assert_eq!(get(dir.path(), &mac, "airplaneMode"), json!("ManualUpdate"));
        assert_eq!(get(dir.path(), &mac, "windNoiseSuppression"), json!(true));
        assert_eq!(get(dir.path(), &mac, "windNoiseDetected"), json!("false"));
        let values = write_and_read_back(
            dir.path(),
            &mac,
            &["airplaneMode=AutomaticUpdate", "windNoiseSuppression=false"],
            &["airplaneMode", "windNoiseSuppression", "windNoiseDetected"],
        );
        assert_reported(
            &values,
            &[json!("AutomaticUpdate"), json!(false), json!("false")],
        );
        let values = write_and_read_back(
            dir.path(),
            &mac,
            &["airplaneMode=ManualUpdate", "windNoiseSuppression=true"],
            &["airplaneMode", "windNoiseSuppression", "windNoiseDetected"],
        );
        assert_reported(
            &values,
            &[json!("ManualUpdate"), json!(true), json!("false")],
        );
    }

    /// D1202/D1202C expose the wind-noise detection information row from their
    /// seven-byte sound-mode block; their suppression writes do not clear it.
    #[test]
    fn the_d1202_family_exposes_its_wind_detection_information() {
        let dir = tempdir().expect("temporary directory");
        for model in [D1202, D1202C] {
            let mac = add_demo(dir.path(), model);
            let settings = list_settings(dir.path(), &mac);
            let ids = settings.as_object().expect("no-categories is an object");
            assert!(
                ids.contains_key("windNoiseDetected"),
                "{model} lists windNoiseDetected"
            );
            assert_eq!(get(dir.path(), &mac, "windNoiseDetected"), json!("false"));
        }
    }
}
