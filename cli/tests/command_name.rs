//! The headless build presents its own name, so it cannot be mistaken for the windowed public command.

#[cfg(test)]
mod tests {
    use std::process::Command;

    fn headless(arguments: &[&str]) -> std::process::Output {
        Command::new(env!("CARGO_BIN_EXE_openscl4-cli"))
            .args(arguments)
            .output()
            .expect("run the headless command line")
    }

    #[test]
    fn the_version_names_the_headless_command() {
        let output = headless(&["--version"]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            format!("openscl4-cli {}\n", env!("CARGO_PKG_VERSION")),
            String::from_utf8_lossy(&output.stdout)
        );
    }

    #[test]
    fn the_usage_names_the_headless_command() {
        let output = headless(&["--help"]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let help = String::from_utf8_lossy(&output.stdout);
        assert!(help.contains("Usage: openscl4-cli"), "{help}");
        // The subcommands are the same as the public command's.
        assert!(help.contains("list-models"), "{help}");
        assert!(help.contains("import-database"), "{help}");
        assert!(help.contains("scenario"), "{help}");
        assert!(
            !help.split_whitespace().any(|word| word == "pilot"),
            "{help}"
        );
    }

    #[test]
    fn the_help_describes_the_headless_build_not_a_window() {
        let output = headless(&["--help"]);
        assert!(output.status.success());
        let help = String::from_utf8_lossy(&output.stdout);
        assert!(
            help.contains("This is the headless build of the openscl4 command line"),
            "{help}"
        );
        // It may point at the desktop command, but it must not describe a window as its own behaviour.
        assert!(
            !help.contains("Started without arguments, this command opens the desktop window"),
            "{help}"
        );
    }

    #[test]
    fn shell_completions_name_the_headless_command() {
        let output = headless(&["completions", "--shell", "bash"]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            String::from_utf8_lossy(&output.stdout).contains("openscl4-cli")
                && String::from_utf8_lossy(&output.stdout).contains("scenario"),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
    }

    #[test]
    fn scenario_is_the_only_supported_name() {
        let output = headless(&["scenario", "--mock-model", "A3954"]);
        assert_eq!(
            output.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let snapshot: serde_json::Value =
            serde_json::from_slice(&output.stdout).expect("scenario JSON");
        assert_eq!(snapshot["model"], "A3954");
        let old = headless(&["pilot", "--mock-model", "A3954"]);
        assert_eq!(old.status.code(), Some(2));
        assert!(old.stdout.is_empty());
        assert!(String::from_utf8_lossy(&old.stderr).contains("unrecognized subcommand"));
    }

    #[test]
    fn invalid_mock_combinations_are_usage_errors() {
        for scenario in [
            "multipoint",
            "unknown-identity",
            "incompatible-state",
            "unknown-tws",
            "one-connected-peer",
        ] {
            let output = headless(&[
                "scenario",
                "--mock-model",
                "A3954",
                "--mock-scenario",
                scenario,
            ]);
            assert_eq!(output.status.code(), Some(2), "{scenario}");
            assert!(output.stdout.is_empty());
            assert!(String::from_utf8_lossy(&output.stderr).contains("--mock-model"));
            assert!(output.stderr.ends_with(b"\n"));
        }
        let missing_model = headless(&["scenario", "--mock-scenario", "multipoint"]);
        assert_eq!(missing_model.status.code(), Some(2));
        assert!(missing_model.stdout.is_empty());
    }

    #[test]
    fn scenario_preserves_argument_errors_and_execution_errors() {
        for arguments in [
            &[
                "scenario",
                "--bluetooth",
                "synthetic",
                "--mock-model",
                "A3954",
            ][..],
            &[
                "scenario",
                "--bluetooth",
                "synthetic",
                "--mock-scenario",
                "unknown-tws",
            ][..],
            &["scenario", "--cycle-mode", "--reset-buttons"][..],
            &["scenario", "--cycle-peers"][..],
            &["scenario", "--peer-index", "1"][..],
            &["scenario", "--mock-model", "unregistered"][..],
        ] {
            let output = headless(arguments);
            assert_eq!(
                output.status.code(),
                Some(2),
                "{arguments:?}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(output.stdout.is_empty());
        }
        let output = headless(&[
            "scenario",
            "--mock-scenario",
            "unknown-identity",
            "--cycle-mode",
        ]);
        assert_eq!(output.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&output.stderr).contains("read-only"));
        assert!(output.stdout.is_empty());
    }
}
