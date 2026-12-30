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
            String::from_utf8_lossy(&output.stdout).contains("openscl4-cli"),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
    }
}
