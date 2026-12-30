#[cfg(test)]
mod tests {
    //! The public `openscl4` command as a user and CI run it.
    //!
    //! The release window needs a display, so the empty argument list is covered by the dispatch unit tests in
    //! `src/entry.rs`. Everything here starts the same binary with arguments: help, argument errors, the catalog JSON
    //! and a virtual device session through the command line that the desktop command dispatches to. On Linux the
    //! empty argument list is also started with no display: it must fail as a window start instead of running the
    //! command line.

    use std::{path::Path, process::Command};

    /// The public command with isolated configuration and device storage, so the tests never read or write user data.
    fn command(directory: &Path) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_openscl4"));
        command.env("XDG_CONFIG_HOME", directory);
        // `dirs` ignores XDG_CONFIG_HOME on Windows, so isolate the Windows directories too.
        command.env("APPDATA", directory);
        command.env("LOCALAPPDATA", directory);
        command.env("OPENSCL4_CONFIG_DIR", directory.join("openscl4"));
        command.env("OPENSCL4_DATABASE_PATH", directory.join("database.sqlite"));
        command
    }

    fn run(directory: &Path, arguments: &[&str]) -> std::process::Output {
        command(directory)
            .args(arguments)
            .output()
            .expect("run the public openscl4 command")
    }

    fn stderr(output: &std::process::Output) -> String {
        String::from_utf8_lossy(&output.stderr).into_owned()
    }

    fn stdout(output: &std::process::Output) -> String {
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    #[test]
    fn help_reports_the_public_command_and_its_subcommands() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let output = run(directory.path(), &["--help"]);

        assert!(output.status.success(), "{}", stderr(&output));
        let help = stdout(&output);
        assert!(help.contains("Usage: openscl4"), "{help}");
        // The desktop command's help describes its own window, unlike the headless build's.
        assert!(
            help.contains("Started without arguments, this command opens the desktop window"),
            "{help}"
        );
        for subcommand in [
            "paired-devices",
            "device",
            "list-models",
            "scenario",
            "completions",
            "import-database",
        ] {
            assert!(
                help.contains(subcommand),
                "{subcommand} is missing from {help}"
            );
        }
    }

    #[test]
    fn argument_errors_keep_the_command_line_exit_codes() {
        let directory = tempfile::tempdir().expect("temporary directory");

        let unknown = run(directory.path(), &["not-a-command"]);
        assert_eq!(Some(2), unknown.status.code(), "{}", stderr(&unknown));
        assert!(
            stderr(&unknown).contains("unrecognized subcommand"),
            "{}",
            stderr(&unknown)
        );

        let invalid_value = run(
            directory.path(),
            &[
                "device",
                "--mac-address",
                "not-a-mac-address",
                "list-settings",
            ],
        );
        assert_eq!(
            Some(2),
            invalid_value.status.code(),
            "{}",
            stderr(&invalid_value)
        );
        assert!(
            stderr(&invalid_value).contains("invalid value"),
            "{}",
            stderr(&invalid_value)
        );

        // Help stays a successful command line start, also below the top level.
        assert!(run(directory.path(), &["--help"]).status.success());
        assert!(
            run(directory.path(), &["device", "--help"])
                .status
                .success()
        );
    }

    #[test]
    fn retired_desktop_option_is_a_usage_error_with_or_without_a_subcommand() {
        let directory = tempfile::tempdir().expect("temporary directory");
        for arguments in [
            &["--desktop-pilot"][..],
            &["--desktop-pilot", "list-models"],
            &["list-models", "--desktop-pilot"],
        ] {
            let output = run(directory.path(), arguments);
            assert_eq!(
                output.status.code(),
                Some(2),
                "{arguments:?}: {}",
                stderr(&output)
            );
            assert!(output.stdout.is_empty());
            assert!(
                stderr(&output).contains("unexpected argument '--desktop-pilot'"),
                "{}",
                stderr(&output)
            );
        }
    }

    #[test]
    fn the_version_is_the_product_version() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let output = run(directory.path(), &["--version"]);

        assert!(output.status.success(), "{}", stderr(&output));
        assert_eq!(
            format!("openscl4 {}\n", env!("CARGO_PKG_VERSION")),
            stdout(&output)
        );
    }

    #[test]
    fn list_models_json_keeps_the_catalog_schema_and_the_public_models() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let output = run(directory.path(), &["list-models", "--json"]);

        assert!(output.status.success(), "{}", stderr(&output));
        let catalog: serde_json::Value =
            serde_json::from_slice(&output.stdout).expect("the catalog is JSON");
        let catalog = catalog.as_array().expect("the catalog is an array");
        use std::collections::BTreeSet;

        use openscq30_lib::DeviceModel;
        use strum::VariantArray;

        let public: BTreeSet<String> = catalog
            .iter()
            .filter_map(|model| {
                let object = model.as_object().expect("a catalog entry is an object");
                // This is what the README generator reads: the model code and its English name.
                assert_eq!(
                    2,
                    object.len(),
                    "a catalog entry holds model and name: {object:?}"
                );
                let code = object["model"]
                    .as_str()
                    .expect("the model code is a string");
                assert!(code.starts_with("Soundcore"), "{code}");
                assert!(
                    !object["name"]
                        .as_str()
                        .expect("the name is a string")
                        .is_empty(),
                    "{code} has no English name"
                );
                (code != "SoundcoreDevelopment").then(|| code.to_owned())
            })
            .collect();

        // The catalog is exactly the models this build implements, without the development-only one. The device
        // list is the single source: no model count is written down here to drift from it.
        let implemented: BTreeSet<String> = DeviceModel::VARIANTS
            .iter()
            .filter(|model| **model != DeviceModel::SoundcoreDevelopment)
            .map(|model| {
                serde_json::to_value(model)
                    .expect("a model serializes to its code")
                    .as_str()
                    .expect("a model code is a string")
                    .to_owned()
            })
            .collect();
        assert_eq!(
            implemented, public,
            "the catalog lists every implemented model"
        );
    }

    #[test]
    fn shell_completions_are_generated_for_the_public_command() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let output = run(directory.path(), &["completions", "--shell", "bash"]);

        assert!(output.status.success(), "{}", stderr(&output));
        assert!(
            stdout(&output).contains("_openscl4") && stdout(&output).contains("scenario"),
            "bash completions must register the public command: {}",
            stdout(&output)
        );
    }

    #[test]
    fn the_command_line_connects_reads_and_confirms_a_write_on_the_virtual_device() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let mac = "00:00:00:00:00:00";

        let add = run(
            directory.path(),
            &[
                "paired-devices",
                "add",
                "--mac-address",
                mac,
                "--model",
                "SoundcoreA3954",
                "--demo",
            ],
        );
        assert!(add.status.success(), "{}", stderr(&add));

        let settings = run(
            directory.path(),
            &[
                "device",
                "--mac-address",
                mac,
                "list-settings",
                "--json",
                "--no-categories",
            ],
        );
        assert!(settings.status.success(), "{}", stderr(&settings));
        let settings: serde_json::Value =
            serde_json::from_slice(&settings.stdout).expect("list-settings is JSON");
        assert_eq!(
            "toggle", settings["wearingDetection"]["type"],
            "the confirmed session state is read through the session: {settings}"
        );

        // The write is reported as applied only after a fresh device read matches it.
        let write = run(
            directory.path(),
            &[
                "device",
                "--mac-address",
                mac,
                "setting",
                "--set",
                "wearingDetection=true",
                "--get",
                "wearingDetection",
            ],
        );
        assert!(write.status.success(), "{}", stderr(&write));
        assert!(
            stdout(&write).contains("wearingDetection: applied (Bool(true))"),
            "{}",
            stdout(&write)
        );

        // A new invocation opens a new connection: it reports the virtual reference value, not the previous session's.
        let read = run(
            directory.path(),
            &[
                "device",
                "--mac-address",
                mac,
                "setting",
                "--get",
                "wearingDetection",
            ],
        );
        assert!(read.status.success(), "{}", stderr(&read));
        assert!(
            stdout(&read).contains("false"),
            "a fresh connection reads the device again: {}",
            stdout(&read)
        );
    }

    /// A start without arguments opens the release window, which needs a display. With no display available the window
    /// start fails; the command line, which prints its usage and needs no display, must not run instead.
    #[cfg(target_os = "linux")]
    #[test]
    fn no_arguments_start_the_window_instead_of_the_command_line() {
        use std::{
            process::Stdio,
            time::{Duration, Instant},
        };

        let directory = tempfile::tempdir().expect("temporary directory");
        let mut child = command(directory.path())
            .env_remove("WAYLAND_DISPLAY")
            // an address no X server listens on, also on a machine that has one
            .env("DISPLAY", ":65530")
            .env("XDG_RUNTIME_DIR", directory.path().join("runtime"))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start the public command without arguments");

        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            if let Some(status) = child.try_wait().expect("poll the window start") {
                let output = child
                    .wait_with_output()
                    .expect("collect the window start output");
                assert!(
                    !status.success(),
                    "the window start must fail without a display"
                );
                assert!(
                    !stdout(&output).contains("Usage:"),
                    "no arguments must start the window, not the command line: {}",
                    stdout(&output)
                );
                return;
            }
            if Instant::now() > deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!("the window start neither failed nor opened a window without a display");
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn public_command_imports_an_explicit_cli_database_without_touching_desktop() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let source = directory.path().join("source.sqlite");
        let desktop = directory.path().join("openscl4/database.sqlite");
        std::fs::create_dir_all(desktop.parent().expect("desktop folder"))
            .expect("create desktop folder");
        std::fs::write(&desktop, b"desktop data").expect("desktop control file");
        let add = command(directory.path())
            .env("OPENSCL4_DATABASE_PATH", &source)
            .args([
                "paired-devices",
                "add",
                "--mac-address",
                "02:00:00:00:00:01",
                "--model",
                "SoundcoreA3954",
                "--demo",
            ])
            .output()
            .expect("populate source via public command");
        assert_eq!(add.status.code(), Some(0), "{}", stderr(&add));
        let previous = std::fs::read(&source).expect("source bytes");
        let destination = directory.path().join("openscl4/cli/database.sqlite");
        let output = command(directory.path())
            .env("OPENSCL4_DATABASE_PATH", &destination)
            .arg("import-database")
            .arg(&source)
            .output()
            .expect("import by public command");
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        let list = command(directory.path())
            .env("OPENSCL4_DATABASE_PATH", &destination)
            .args(["paired-devices", "list", "--json"])
            .output()
            .expect("imported records");
        assert_eq!(list.status.code(), Some(0), "{}", stderr(&list));
        let records: serde_json::Value =
            serde_json::from_slice(&list.stdout).expect("saved-device JSON");
        assert_eq!(records[0]["model"], "SoundcoreA3954");
        assert_eq!(std::fs::read(&source).expect("source unchanged"), previous);
        assert_eq!(
            std::fs::read(&desktop).expect("desktop unchanged"),
            b"desktop data"
        );
    }

    #[test]
    fn scenario_reports_the_same_confirmed_state_through_the_public_binary() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let read = run(directory.path(), &["scenario", "--mock-model", "A3954"]);
        assert_eq!(read.status.code(), Some(0), "{}", stderr(&read));
        let initial: serde_json::Value =
            serde_json::from_slice(&read.stdout).expect("scenario JSON");
        assert_eq!(initial["model"], "A3954");
        assert_eq!(initial["soundMode"], "NoiseCanceling");
        let cycle = run(
            directory.path(),
            &["scenario", "--mock-model", "A3954", "--cycle-mode"],
        );
        assert_eq!(cycle.status.code(), Some(0), "{}", stderr(&cycle));
        let cycle: serde_json::Value = serde_json::from_slice(&cycle.stdout).expect("cycle JSON");
        assert_eq!(cycle["soundMode"], initial["soundMode"]);
        assert_eq!(cycle["modeCycle"]["changed"]["soundMode"], "Normal");
        assert_eq!(
            cycle["modeCycle"]["restored"]["soundMode"],
            initial["soundMode"]
        );
        let denied = run(
            directory.path(),
            &[
                "scenario",
                "--mock-scenario",
                "unknown-identity",
                "--cycle-mode",
            ],
        );
        assert_eq!(denied.status.code(), Some(1), "{}", stderr(&denied));
        assert!(stderr(&denied).contains("read-only"));
        for mock in ["unknown-identity", "multipoint"] {
            let conflict = run(
                directory.path(),
                &["scenario", "--mock-model", "A3954", "--mock-scenario", mock],
            );
            assert_eq!(conflict.status.code(), Some(2), "{}", stderr(&conflict));
            assert!(conflict.stdout.is_empty());
            assert!(stderr(&conflict).contains("--mock-model"));
        }
        let rejected = run(directory.path(), &["pilot", "--mock-model", "A3954"]);
        assert_eq!(rejected.status.code(), Some(2), "{}", stderr(&rejected));
        assert!(rejected.stdout.is_empty());
        assert!(stderr(&rejected).contains("unrecognized subcommand"));
    }
}
