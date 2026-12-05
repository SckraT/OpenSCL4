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
