#[cfg(test)]
mod tests {
    use std::{path::Path, process::Command};

    use insta_cmd::{assert_cmd_snapshot, get_cargo_bin};
    use tempfile::tempdir;

    fn cli(dir: &Path) -> Command {
        let mut cmd = Command::new(get_cargo_bin("openscl4-cli"));
        cmd.env("XDG_CONFIG_HOME", dir.to_str().unwrap());
        // `dirs` ignores XDG_CONFIG_HOME on Windows, so isolate the Windows config/data dirs too.
        cmd.env("APPDATA", dir.to_str().unwrap());
        cmd.env("LOCALAPPDATA", dir.to_str().unwrap());
        // Keep each test's database separate on every platform.
        cmd.env("OPENSCL4_DATABASE_PATH", dir.join("database.sqlite"));
        cmd
    }

    #[test]
    fn add_device() {
        let dir = tempdir().unwrap();
        assert_cmd_snapshot!(
            cli(dir.path())
                .arg("paired-devices")
                .arg("add")
                .arg("--mac-address")
                .arg("00:00:00:00:00:00")
                .arg("--model")
                .arg("SoundcoreA3027"),
                @r"
        success: true
        exit_code: 0
        ----- stdout -----
        Paired

        ----- stderr -----
        "
        );
        assert_cmd_snapshot!(cli(dir.path()).arg("paired-devices").arg("list"), @r"
        success: true
        exit_code: 0
        ----- stdout -----
        Device Model  	MAC Address      	Demo Mode
        SoundcoreA3027	00:00:00:00:00:00	No       

        ----- stderr -----
        ");
    }

    #[test]
    fn add_demo_device() {
        let dir = tempdir().unwrap();
        assert_cmd_snapshot!(
            cli(dir.path())
                .arg("paired-devices")
                .arg("add")
                .arg("--mac-address")
                .arg("00:00:00:00:00:00")
                .arg("--model")
                .arg("SoundcoreA3027")
                .arg("--demo"),
                @r"
        success: true
        exit_code: 0
        ----- stdout -----
        Paired

        ----- stderr -----
        "
        );
        assert_cmd_snapshot!(cli(dir.path()).arg("paired-devices").arg("list"), @r"
        success: true
        exit_code: 0
        ----- stdout -----
        Device Model  	MAC Address      	Demo Mode
        SoundcoreA3027	00:00:00:00:00:00	Yes      

        ----- stderr -----
        ");
    }

    #[test]
    fn remove_device() {
        let dir = tempdir().unwrap();
        assert_cmd_snapshot!(
            cli(dir.path())
                .arg("paired-devices")
                .arg("add")
                .arg("--mac-address")
                .arg("00:00:00:00:00:00")
                .arg("--model")
                .arg("SoundcoreA3027"),
                @r"
        success: true
        exit_code: 0
        ----- stdout -----
        Paired

        ----- stderr -----
        "
        );
        assert_cmd_snapshot!(
            cli(dir.path())
                .arg("paired-devices")
                .arg("remove")
                .arg("--mac-address")
                .arg("00:00:00:00:00:00"),
                @r"
        success: true
        exit_code: 0
        ----- stdout -----
        Unpaired

        ----- stderr -----
        "
        );
        assert_cmd_snapshot!(cli(dir.path()).arg("paired-devices").arg("list"), @r"
        success: true
        exit_code: 0
        ----- stdout -----
        Device Model	MAC Address	Demo Mode

        ----- stderr -----
        ");
    }

    #[test]
    fn importing_a_saved_record_keeps_source_and_destination_independent() {
        let source = tempdir().expect("source directory");
        let destination = tempdir().expect("destination directory");
        let address = "02:00:00:00:00:01";
        let paired = cli(source.path())
            .args([
                "paired-devices",
                "add",
                "--mac-address",
                address,
                "--model",
                "SoundcoreA3027",
                "--demo",
            ])
            .output()
            .expect("pair source device");
        assert_eq!(paired.status.code(), Some(0));
        let source_file = source.path().join("database.sqlite");
        let before = std::fs::read(&source_file).expect("source before import");
        let imported = cli(destination.path())
            .arg("import-database")
            .arg(&source_file)
            .output()
            .expect("explicit import");
        assert_eq!(
            imported.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&imported.stderr)
        );
        let listed = cli(destination.path())
            .args(["paired-devices", "list", "--json"])
            .output()
            .expect("list imported record");
        let records: serde_json::Value =
            serde_json::from_slice(&listed.stdout).expect("record JSON");
        assert_eq!(records[0]["model"], "SoundcoreA3027");
        assert_eq!(records[0]["isDemo"], true);
        assert_eq!(
            cli(destination.path())
                .args(["paired-devices", "remove", "--mac-address", address])
                .status()
                .expect("remove imported record")
                .code(),
            Some(0)
        );
        assert_eq!(
            std::fs::read(&source_file).expect("source unchanged"),
            before
        );
        let retry = cli(destination.path())
            .arg("import-database")
            .arg(&source_file)
            .output()
            .expect("repeat import");
        assert_eq!(retry.status.code(), Some(1));
        let listed = cli(destination.path())
            .args(["paired-devices", "list", "--json"])
            .output()
            .expect("list again");
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&listed.stdout).expect("empty JSON"),
            serde_json::json!([])
        );
    }
}
