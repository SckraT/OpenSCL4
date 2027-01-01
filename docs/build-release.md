# Building and releasing OpenSCL4

Build all [release clients](development.md#release-clients) from one revision under [ADR-0002](adr/0002-one-version-one-revision.md). Check [platform status](../README.md#platforms) for published support, the [architecture overview](architecture/overview.md) for client entry points and [client isolation](development.md#client-isolation) for the dependency and virtual acceptance checks.

## Inputs and tools

Use Python 3.11 or newer. Product version comes from `[workspace.package].version` in `Cargo.toml`; `Cargo.lock`, `rust-toolchain.toml`, `.build-tool-versions`, the Gradle wrapper and Gradle version catalog fix the other inputs. CI and local packaging call `scripts/release.py` on the appropriate operating system. This controls inputs and records provenance; it does not promise byte-identical packages.

Use the exact versions in [`.build-tool-versions`](../.build-tool-versions), not the newest system defaults. Install the Rust target for the chosen platform. Android also needs the corresponding NDK targets and SDK licences; set `JAVA_HOME` and `ANDROID_HOME`. Windows needs Visual Studio C++ build tools and the pinned Inno compiler, discoverable through `ISCC`, `.local/iscc/ISCC.exe` or its normal installation path. Platform setup is covered in [Windows](build-windows.md), [Android](build-android.md) and [Linux](build-linux.md).

Build Linux packages on x86_64 Ubuntu 24.04, including when targeting Ubuntu 26.04. Install the build dependencies listed in `.github/workflows/build.yml`; the release script bundles the library's supported native dependencies, but the package still declares desktop/Bluetooth runtime dependencies. A newer build host can raise the minimum glibc requirement and is rejected. For the AppImage, `.build-tool-versions` pins the version and SHA-256 of `appimagetool` and the AppImage runtime; the AppImage build downloads them into `.local/appimage/` and refuses a file with another hash, as the Gradle wrapper does with its distribution. To move to newer tools, change both lines of each pin together.

To check the Desktop build and the headless model catalog, run these commands from the repository root.

```text
cargo build --locked -p openscl4-desktop --bin openscl4
cargo run --locked -p openscl4-cli --bin openscl4-cli -- list-models --json
```

Run `target/debug/openscl4` (`.exe` on Windows) once with `--help` and once without arguments to check the CLI and the window. In the Windows release build a terminal waits for subcommands and receives the exit code. Starting the window releases its console without closing a shared terminal.

Use a temporary `OPENSCL4_CONFIG_DIR` for the window and a separate `OPENSCL4_DATABASE_PATH` for the CLI. The [former database override](https://github.com/SckraT/OpenSCL4/blob/b8a90ab56cd0900a3b418b2d6a4684bc34c6e35a/docs/build-release.md#L23) is ignored. Update scripts before running them. See [local data and explicit import](development.md#local-data).

Android uses `io.github.sckrat.openscl4` for release builds and `io.github.sckrat.openscl4.debug` for debug builds. Verify that upgrades preserve OpenSCL4 data and that a separate installation of the original application remains untouched. Follow [ADR-0003](adr/0003-separate-application-identity.md).

## Version and platform builds

Check `python scripts/release.py version` against the proposed tag. The source version alone does not establish publication. Keep the Android version code increasing. For a version change, replace the example version with the intended release version.

```text
python scripts/release.py set-version 2.14.0
cargo check -p openscl4-desktop -p openscl4-android
```

Review and include the resulting Cargo lockfile changes with the source. The setter also replaces the first `Unreleased` changelog heading. Commit the complete source before a release build and use one `v<version>` tag. A platform hotfix increments the common patch version and rebuilds every platform.

Run each command on its matching host, from the same commit:

```text
python scripts/release.py build windows
python scripts/release.py build linux
python scripts/release.py build linux-appimage
python scripts/release.py build android --abi arm64-v8a
python scripts/release.py build android --abi armeabi-v7a
python scripts/release.py build android --abi x86_64
python scripts/release.py build android --abi x86
```

Outputs go to `build-output/`. Windows produces a portable EXE and a per-user installer; Linux produces `.deb` and `.tar.gz`; Android produces one APK per ABI. The optional `linux-appimage` build stages the same release binary and files as the Linux build and packs them as an AppImage with its own report, so its failure leaves the `.deb`, the `.tar.gz` and their report. Each job records the source revision, version, actual/configured tools, build parameters, duration and package hashes in `build-*.json`; the configured tools include the SHA-256 pins of the AppImage tools, which the build refuses to use with any other hash. For PowerShell Android builds, make the Gradle wrapper discoverable as described in [the Android guide](build-android.md#release-or-preview-apks).

For a local source preview, append `--allow-dirty`. For an unsigned Android preview, append `--unsigned`. These flags mark the build as preview; stable verification rejects it. A dirty manifest's commit identifies its base, not all uncommitted contents.

## Product name checks

Run `python scripts/cleanup_check.py --base HEAD^1 --inventory` on a commit. It lists every retained line and its reason, checks the exact lines including repeated occurrences against [the registry](../scripts/cleanup_exceptions.json), and rejects retired paths. The first parent supplies the source coverage comparison only. Keep original credits, frozen evidence, negative checks, [upgrade notes](../CHANGELOG.md) and the minimum inputs for [direct upgrades](adr/0003-separate-application-identity.md). Never refresh the registry from unreviewed output.

The packaging workflow checks extracted Linux trees, the installed Windows tree, the portable executable and decompressed APK entries. To repeat a check, run `python scripts/check_package_names.py` with a mode and path. Use `tree` for the unpacked package root, `apk` for each APK, `file` for a plain resource or log, and `desktop` or `cli` for a trusted executable built from this checkout. The command checks run in a temporary data directory and inspect output and diagnostics for both help pages, five shell completions, the model catalog and a virtual A3954 session.

## Android signing

Use the existing OpenSCL4 signing key for updates. Only when establishing a new signing identity, `python scripts/create-signing-key.py` creates the private `.local/signing/openscl4.p12`, ignored `android/openscl4-keystore.properties` and `.local/signing/openscl4-signing-backup.zip`. It refuses to overwrite existing material.

Copy the backup to separate protected storage before publishing or removing the worktree. A copy on the same disk is not disaster recovery. Do not commit keys, passwords or backup archives. The old application's keystore is not used.

For signed CI builds, configure repository Actions secrets `OPENSCL4_KEYSTORE_BASE64` (the PKCS12 file encoded as base64) and `OPENSCL4_KEY_PASSWORD` (its password). The alias is `openscl4`. Use a private secret-management interface and keep these values out of logs and chat. CI reconstructs the ignored local configuration. `apksigner` verifies the APKs. The public certificate SHA-256 must agree across all ABIs. Check Windows Authenticode separately.

## CI and verification

The [release workflow](../.github/workflows/build.yml) checks out the source job’s exact commit for every platform.

- A manual run builds and verifies preview artifacts. Choose `platforms: linux` for [Linux packages only](build-linux.md#development-and-packaging).
- A `v*` tag matching the `Cargo.toml` version also publishes the verified bundle as a pre-release. Stable acceptance still requires the physical checks below.
- Mandatory checks include `.deb` install and removal on Ubuntu 24.04 and 26.04, X11, nested Wayland and closing without a tray. Keep the results of actual GNOME and KDE sessions separate.
- Linux uploads its packages before the optional AppImage step. A successful build adds `release-linux-appimage` and its report to the bundle. A missing artifact or failed [AppImage check](build-linux.md#verification) can fail the workflow even when the bundle is available. The bundle waits for the Linux build and mandatory checks independently of the AppImage check.

Check out the commit being verified. Download all required platform packages and six build reports into `build-output/` or pass `--output` with their directory. Verify a complete preview set, including unsigned builds, with the following command.

```text
python scripts/release.py verify --preview
```

To include the optional AppImage, supply both the package and `build-linux-appimage.json`. Verification checks its hash, version, commit, identity and tool pins and includes it in `SHA256SUMS`. To omit it, leave both files out. CI runs `--appimage-extract-and-run`. Verify the default FUSE start in a [desktop session](https://github.com/SckraT/OpenSCL4/issues/48) before claiming it works.

For stable verification, use signed Android packages, clean source builds and a real Linux Liberty 4 Pro check for the exact commit. Record truthful results in a JSON file of this form; change a check to `true` only after it passes:

```json
{
    "commit": "FULL_SOURCE_COMMIT",
    "model": "Liberty 4 Pro",
    "connect": false,
    "settings": false,
    "reconnect": false,
    "suspendResume": false,
    "quit": false
}
```

Run `python scripts/release.py verify --linux-evidence path/to/linux-qa.json`. Verification checks the complete package set, matching version/revision/identity/tool pins/certificate and package hashes, then writes `SHA256SUMS`. It checks manifests and recorded evidence; it does not run the physical checks or authenticate a manually edited report.

For stable Linux desktop acceptance on x86_64, cover these sessions.

| Distribution  | Desktop    | Session         |
| ------------- | ---------- | --------------- |
| Ubuntu 24.04  | GNOME      | Wayland and X11 |
| Kubuntu 24.04 | KDE Plasma | X11             |
| Ubuntu 26.04  | GNOME      | Wayland         |
| Kubuntu 26.04 | KDE Plasma | Wayland         |

Check install, startup, removal, close without a tray, hiding only with a registered tray, recovery when the tray disappears and clean shutdown. Record session details alongside the JSON. Repeat real-device tests after Bluetooth or connection-lifecycle changes. The [archived release plan](history/archive.md#plans) records the original platform decisions.

Pushing a `v<version>` tag publishes the verified bundle to [SckraT/OpenSCL4 Releases](https://github.com/SckraT/OpenSCL4/releases) as a pre-release. Every package is attached together with `SHA256SUMS` and the `build-*.json` provenance reports, and the notes name the source commit. Re-running the tag job refreshes the assets in place instead of failing. The workflow never publishes a stable release automatically: it verifies the set with `verify --preview` and cannot run the Linux session matrix or a real Liberty 4 Pro check. Promote the pre-release, clear its pre-release flag, or publish a stable release only after those checks pass for that commit. Stores, Flatpak and an updater are not part of this first stage; the AppImage is built as a preview format but is not part of it either.
