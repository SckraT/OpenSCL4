# Building and releasing OpenSCL4

OpenSCL4 uses Compose on Android and Slint in `desktop/` on Windows and Linux.

Build the [release clients](development.md#release-clients) from a single revision. See [platform status](../README.md#platforms) for published support and the [client isolation checks](development.md#client-isolation) for the dependency and virtual acceptance gates.

## Inputs and tools

Use Python 3.11 or newer. Product version comes from `[workspace.package].version` in `Cargo.toml`; `Cargo.lock`, `rust-toolchain.toml`, `.build-tool-versions`, the Gradle wrapper and Gradle version catalog fix the other inputs. CI and local packaging call `scripts/release.py` on the appropriate operating system. This controls inputs and records provenance; it does not promise byte-identical packages.

Use the exact versions in [`.build-tool-versions`](../.build-tool-versions), not the newest system defaults. Install the Rust target for the chosen platform. Android also needs the corresponding NDK targets and SDK licences; set `JAVA_HOME` and `ANDROID_HOME`. Windows needs Visual Studio C++ build tools and the pinned Inno compiler, discoverable through `ISCC`, `.local/iscc/ISCC.exe` or its normal installation path. Platform setup is covered in [Windows](build-windows.md), [Android](build-android.md) and [Linux](build-linux.md).

Build Linux packages on x86_64 Ubuntu 24.04, including when targeting Ubuntu 26.04. Install the build dependencies listed in `.github/workflows/build.yml`; the release script bundles the library's supported native dependencies, but the package still declares desktop/Bluetooth runtime dependencies. A newer build host can raise the minimum glibc requirement and is rejected. For the AppImage, `.build-tool-versions` pins the version and SHA-256 of `appimagetool` and the AppImage runtime; the AppImage build downloads them into `.local/appimage/` and refuses a file with another hash, as the Gradle wrapper does with its distribution. To move to newer tools, change both lines of each pin together.

For desktop development:

```text
cargo build --locked -p openscq30-desktop --bin openscl4
cargo run --locked -p openscq30-cli --bin openscl4-cli -- list-models --json
cargo test --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android
```

The executable is `target/debug/openscl4[.exe]`. It opens the window without arguments and runs the command line for every subcommand, so the packaged desktop program is also the CLI. The Windows release build is a console program, so a terminal waits for a subcommand and keeps its exit code; a window start releases the console again before the window opens and leaves a console shared with the terminal untouched. Set `OPENSCL4_CONFIG_DIR` for the window and `OPENSCQ30_DATABASE_PATH` for CLI database tests. Use fresh temporary locations for both. The normal data directory is the platform configuration directory followed by `openscl4`. Android's release application ID is `io.github.sckrat.openscl4`, with `.debug` appended for debug builds. OpenSCQ30 data is not imported automatically.

## Version and platform builds

The version in `Cargo.toml` records the source version. See [OpenSCL4 Releases](https://github.com/SckraT/OpenSCL4/releases) for published packages. Change the common version with:

```text
python scripts/release.py set-version 1.1.0
cargo check -p openscq30-desktop -p openscq30-android
```

Review and include the resulting Cargo lockfile changes with the source. The setter also replaces the first `Unreleased` changelog heading. Commit the complete source before a release build and use one `v<version>` tag. A platform hotfix increments the common patch version and rebuilds every platform.

OpenSCL4 1.1.0 follows the public 1.0.2 and can replace installed 2.14.0 builds. Android keeps `versionName` at `1.1.0` and uses `2_000_000 + major * 1_000_000 + minor * 1_000 + patch` for `versionCode`. The resulting code, `3001000`, is above `1000002` and `2014000`. The packager checks both values in Gradle's `output-metadata.json`. Check the package ID and signing certificate when verifying an in-place update with `adb install -r`.

The Debian package uses epoch `1:` in its control `Version` field, so `1:1.1.0` sorts after `1.0.2` and `2.14.0`. Keep that epoch for future Debian builds. Use `dpkg-deb -f openscl4_1.1.0_amd64.deb Version` to check the packaged field. The filename, build report and other packages use the common version `1.1.0`.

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

## Android signing

Create the new line's permanent key once with `python scripts/create-signing-key.py`. It refuses to overwrite existing material. It creates the private `.local/signing/openscl4.p12`, ignored `android/openscl4-keystore.properties`, and `.local/signing/openscl4-signing-backup.zip`. Do not run this to rotate a released key. Keep this key for subsequent OpenSCL4 updates.

Copy the backup to separate protected storage before publishing or removing the worktree. A copy on the same disk is not disaster recovery. Do not commit keys, passwords or backup archives. The old application's keystore is not used.

For signed CI builds, configure repository Actions secrets `OPENSCL4_KEYSTORE_BASE64` (the new PKCS12 file encoded as base64) and `OPENSCL4_KEY_PASSWORD` (its generated password). Alias is `openscl4`. Transfer these through a private secret-management interface; do not print them to a shared terminal or chat. CI reconstructs ignored local signing configuration. Signed APKs are checked with `apksigner`, and their public certificate SHA-256 must agree across all ABIs. Windows initially ships without Authenticode.

## CI and verification

The `OpenSCL4 release builds` workflow supports manual preview runs and `v*` tags. A manual run with `platforms: linux` builds and checks only the Linux packages, without the complete bundle; [the Linux guide](build-linux.md#development-and-packaging) shows the commands. All platform jobs check out the source job's exact commit. Its Linux package checks install/remove the `.deb` on Ubuntu 24.04 and 26.04, exercise X11 and nested Wayland, and test closing without a tray. These checks do not replace GNOME/KDE session and real-headphone QA. After uploading those packages, the Linux job builds the AppImage from the same checkout and release binary in a step that may fail, and uploads it with its report as its own artifact, `release-linux-appimage`. A separate check starts it without FUSE on Ubuntu 24.04 and 26.04, under X11 and nested Wayland, and keeps its logs when it fails; [the Linux guide](build-linux.md#verification) describes it. The AppImage is not a release gate: a failed AppImage build leaves the Linux job, its package checks and the bundle, and uploads no AppImage artifact, so that check fails and the run is still marked failed. Failed jobs block assembling the complete preview bundle, except that AppImage check. The bundle starts only after the Linux job has ended, so it carries the AppImage and its report exactly when that build succeeded. Successful individual jobs retain their artifacts. A `v*` tag whose name matches the `Cargo.toml` version additionally publishes that verified bundle as a pre-release, with the AppImage attached exactly when the bundle carries it; a manual run only builds and verifies, and keeps its artifact.

Download the platform packages and all six required build reports into one output directory. Verify an unsigned or otherwise preliminary complete set with:

```text
python scripts/release.py verify --preview
```

The AppImage has its own report, `build-linux-appimage.json`. When a set includes it, verification holds that report to the same version, commit, identity and tool pins as the others, checks the AppImage's hash and writes it to `SHA256SUMS`. Neither preview nor stable verification requires it: to verify or publish a set without the AppImage, leave out the AppImage and its report; no report needs editing. The AppImage is not a release gate, and whether it is published with a stable release is decided at publication. CI starts it only with `--appimage-extract-and-run`; its default start through FUSE on a desktop system is left to the manual QA in SckraT/OpenSCL4#48.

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

Before first stable publication, verify these sessions on x86_64: Ubuntu 24.04 GNOME Wayland and X11; Kubuntu 24.04 X11; Ubuntu 26.04 GNOME Wayland; Kubuntu 26.04 Wayland. Check install/start/remove, no-tray close, hiding only with a registered tray, recovery when the tray disappears, and clean shutdown. Record session details alongside the JSON. Repeat real-device tests after Bluetooth or connection-lifecycle changes. Test installation alongside OpenSCQ30 and upgrades within the OpenSCL4 line with its own data.

Pushing a `v<version>` tag publishes the verified bundle to [SckraT/OpenSCL4 Releases](https://github.com/SckraT/OpenSCL4/releases) as a pre-release. Every package is attached together with `SHA256SUMS` and the `build-*.json` provenance reports, and the notes name the source commit. Re-running the tag job refreshes the assets in place instead of failing. The workflow never publishes a stable release automatically: it verifies the set with `verify --preview` and cannot run the Linux session matrix or a real Liberty 4 Pro check. Promote the pre-release, clear its pre-release flag, or publish a stable release only after those checks pass for that commit. Stores, Flatpak and an updater are not part of this first stage; the AppImage is built as a preview format but is not part of it either.
