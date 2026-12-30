---
name: openscl4-checks
description: "Run OpenSCL4 checks for clients, core, transports, protocol fixtures, Android parity, UniFFI, CLI scenarios, Windows tray and vendored skills. Use for changes in these areas, before committing, or when CI fails."
---

# OpenSCL4 checks

Run the applicable checks from the repository root. The development guide describes the client checks and workflow triggers. [Development guide](../../../docs/development.md#checks)

## 1. Narrow loop while editing

### Client isolation

For changes to shared client dependencies, run `python -B scripts/legacy_boundary_check.py --check` for source and manifest boundaries and `python -B scripts/check_cargo_boundaries.py` for the four separate Cargo graphs and the negative probe. The probe must detect both a retired package and a graphical CLI dependency after Cargo resolves their aliases. A workspace build can hide differences between clients.

Run `bash scripts/check-modular-clients.sh` from the repository root on Linux. It exports **committed HEAD**, rejects retired driver paths, and runs the Desktop suite under `dbus-run-session`. From Windows, verify [test-modular-clients](../../../.github/workflows/test.yml) and the platform jobs on the submitted SHA. See [client isolation](../../../docs/development.md#client-isolation).

### Session and parity checks

Use [testing standards](../../../docs/agents/testing-standards.md) to choose the evidence layer. When changing a write, cover fresh pre-read, no-frame refusal, own response, stale response, missing confirmation and the affected disconnect/retry paths. For ACK-only actions, suppress the second ACK and delay only the first one. Run the relevant model, session and bridge suites, including existing regressions for shared behavior.

Run from the root for shared settings, parity data, client adapters or protocol changes. Use `python3` on Linux.

```sh
python -B scripts/model_parity_surfaces.py --check
```

On branches containing the Android inventory, also run the following. Inspect [Android CI](../../../.github/workflows/test-android.yml) on the checked revision. A0 checks structure. For A6 acceptance the strict check must pass, even if a partial branch previously reported known gaps. If the task requires A6 and the script is missing, verify the target branch and report the missing prerequisite.

```sh
python -B scripts/model_parity_android.py --check
python -B scripts/model_parity_android.py --check --strict
python -B -m unittest discover -s scripts/tests -p "test_model_parity_android*.py"
```

For a shared behavior change, follow [shared contracts](../../../docs/agents/testing-standards.md#shared-contracts). Run the target regression, an unaffected control and the tests for each affected client. Record the old and new results for changed expectations.

### Android bridge and client

Run the Rust boundary, profile and corpus checks on the supported host. From the repository root run

```sh
cargo test --locked -p openscq30-android -p openscl4-profiles
cargo test --locked -p openscl4-protocol --test conformance
```

Use the pinned Android toolchain. From `android/` use `./gradlew` on Linux or `.\gradlew.bat` on Windows. Regenerate and assemble after exported API or binding changes. Run the matching JVM and Robolectric suites for changed client behavior. For affected UI or lifecycle acceptance, run instrumentation separately on an available emulator.

```sh
./gradlew :app:generate-uniffi-bindings-debug-x86_64
./gradlew :buildSrc:test :app:testX86_64DebugUnitTest :app:compileX86_64DebugAndroidTestKotlin
./gradlew :app:assembleX86_64Debug
./gradlew :app:connectedX86_64DebugAndroidTest
```

For an end-to-end write, identify the Kotlin test that opens the real bridge with a virtual connector and observes the outgoing frame and typed outcome. Report Rust, JVM, Robolectric, emulator and physical results separately. Record the SHA, test counts, skips and ABI/API where applicable. A passing JVM suite cannot certify a phone run.

### Release clients

```sh
cargo test --locked -p openscq30-lib -p openscq30-desktop
cargo clippy --locked -p openscq30-lib -p openscq30-desktop --all-targets -- -D warnings
cargo fmt --all --check
```

Add `-p openscq30-android` to both cargo commands when `android/src/`, `lib/src/api/` or an exported UniFFI type changed. CI runs that package's host checks on Linux, so a Windows-only pass is not the full gate for it.

Done when every command exits 0.

### Core, transports and CLI scenarios

Start with tests for the changed package on its supported host. For model, session or virtual transport changes, test them together.

```sh
cargo test --locked -p openscl4-models -p openscl4-session -p openscl4-transport-mock
```

For framing or conformance fixture changes, run `cargo test --locked -p openscl4-protocol --test conformance`. For CLI scenario changes, use the scenario command in the full core gate below. For changes to the user-facing device settings commands, run `cargo test --locked -p openscq30-cli --test device`. The public `openscl4` command opens the Slint window without arguments and runs that command line for subcommands; the headless `openscl4-cli` build names itself and keeps the command line free of Slint. `cargo test --locked -p openscq30-desktop --test entrypoint` covers the dispatch, the help and exit codes, the catalog JSON and a virtual device session through the public binary, and `cargo test --locked -p openscq30-cli --test command_name` covers the headless name.

For changes to session writes, cover the affected cases at the public `SessionHandle` boundary with virtual time. [Review standards](../../../docs/agents/review-standards.md#project-rules-cite-the-source)

- Submit a preset and a live EQ value back to back in both orders. Assert the final curve, including the case of a preset without EQ.
- Disconnect between two preset fields under both reconnect policies. Assert the typed interruption and confirmed state in the outcome and the session view.
- Check the gain bounds, typed rejections for invalid curves and unsupported live EQ, and unchanged device settings after an invalid mixed preset. Confirm that changing ambient mode on the virtual A3062 preserves its applied EQ curve.
- Verify the outbound bytes and confirm the result from an independent measured reply. The A3062 test replays captured EQ state before the custom write, after it and after restoration. [A3062 capture](../../../core/data/README.md#a3062-equalizer-write-and-read-back)

Done when the relevant package and scenario tests pass. The session suites `live_eq_presets`, `a3062_equalizer_capture`, `a3027_family_replay` and `a3031_replay` run in the command above.

For changes to model discovery or session write admission, use the same package command and exercise the affected paths.

- Through `SessionHandle` and the virtual transport, assert the typed rejection and record the outbound commands. Each read-only scenario sends only the verified reads used to identify or synchronize the device. Keep the measured known-model path working.
- For a model with its own framing, assert the checksummed probe fallback, the exact checksum-less frame bytes and the targeted read-back. The A3116 test covers the firmware 38.39 voice-prompt boundary and the power-off acceptance and link termination. [A3116 session test](../../../core/crates/session/tests/a3116.rs)
- In `SessionMachine` with virtual time, deliver a state frame received before the request and assert that it cannot complete synchronization. During a write, assert that an unrelated frame preserves confirmed state and the existing deadline. Deliver the matching reply and assert completion for the original command ID. Include events from a prior connection generation when changing generation handling.
- For diagnostic capture changes, check each unrecognized inbound record in `frames.jsonl` for `metadata_only` and the absence of `frame_hex`. Check the archive and the exposed state or events for raw MAC addresses and serial numbers, including their hexadecimal representations.

## 2. Full core and scenario gate

For changes to the core, transports, their fixtures or CLI scenarios, run `cargo test --locked` with the `openscl4-*` package flags from each platform's Rust test step. Include `openscl4-transport-windows` on Windows and `openscl4-transport-bluez` on Linux. On Linux also run the core and CLI Clippy commands from the lint workflow with `--all-targets` or the explicit CLI targets shown there and `-D warnings`. [Windows tests](../../../.github/workflows/test-windows.yml) · [Linux tests](../../../.github/workflows/test.yml) · [Lint](../../../.github/workflows/lint.yml)

Run the virtual CLI scenarios on both hosts.

```sh
cargo test --locked -p openscq30-cli --test device
cargo test --locked -p openscq30-cli --test scenario_a3954 --test scenario_a3062 --test scenario_a3949 --test scenario_a3028 --test scenario_a3947_a3955 --test scenario_a3953 --test scenario_a3957 --test scenario_a3027 --test scenario_a3116 --test scenario_separate_identity --test scenario_a3035 --test scenario_a3004_a3005_a3033 --test scenario_dual_battery --test scenario_a3944_family --test scenario_dual_with_peers --test scenario_a3931 --test scenario_a3933 --test scenario_d1301 --test scenario_d1202
```

Use CI for any host unavailable locally. Done when the tests on both hosts and the applicable lint checks pass on the submitted commit.

## 3. Release-client gate on Windows

```powershell
cargo test --locked -p openscq30-lib -p openscq30-desktop
cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android --all-targets -- -D warnings
cargo fmt --all --check
python -m unittest discover -s scripts/tests -v
```

```powershell
cd android; .\gradlew.bat testX86_64DebugUnitTest
```

Use `python`, not `python3`, on Windows. The Gradle task needs JDK 21 and the Android SDK; pinned versions are in `.build-tool-versions`, and `rust-toolchain.toml` is selected by rustup automatically. `--locked` requires an up-to-date `Cargo.lock` on disk. Review intended dependency changes and test them before committing the manifest and lockfile together.

Done when all commands exit 0. If only `openscq30-android` fails on Windows, run that check on Linux or dispatch CI — keep the package in the gate.

## 4. Release-client gate on Linux/CI

```sh
dbus-run-session -- cargo test --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android
cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android --all-targets -- -D warnings
cargo fmt --all --check
python3 -m unittest discover -s scripts/tests -v
just format-check
```

`just format-check` adds ktlint (Android/Kotlin) and Prettier (Markdown) on top of rustfmt; `just shellcheck` checks shell scripts. Both recipes need bash, so on Windows run them from Git Bash/WSL or rely on CI. Use the Prettier version pinned in `.github/workflows/lint.yml`: CI fails without Prettier, while a local run skips Markdown when it is missing. A Windows checkout with `core.autocrlf=true` has CRLF files that Prettier rejects; check them by hand with `--end-of-line auto`.

Done when every command exits 0.

## 5. Docs and generated artifacts

- Changed `README.md.in` or a `DeviceModel` variant: edit the template first, then regenerate with `bash scripts/generate-readme` (needs bash, `jq`, `sd` and Prettier). On Windows use Git Bash with the same tools. Check the generated diff and run the Python suite.
- Changed `scripts/release.py` or its tests: the Python suite is the gate.
- Changed the exported UniFFI API: regenerate Kotlin bindings through the Android Gradle build (`generate-uniffi-bindings-*` tasks) and rebuild the app; native types and Kotlin wrappers must agree.
- For Markdown changes under `docs/agents/` or `.agents/skills/`, pass the changed files directly to the pinned Prettier and verify their relative links.
- For vendored skill additions or updates, use `skills-lock.json` and the copied source revision to verify the applicable license text and notices against the registry. [Third-party licenses](../../THIRD_PARTY_LICENSES.txt)

Done when `python -m unittest discover -s scripts/tests -v` is green and `git status` shows no regenerated-but-uncommitted artifact you did not intend.

## 6. CI dispatch when local checks are not enough

Dispatch only when the push or pull request did not already start the run for that revision:

```sh
gh workflow run lint.yml --repo SckraT/OpenSCL4 --ref <branch>
gh workflow run test.yml --repo SckraT/OpenSCL4 --ref <branch>
gh workflow run test-windows.yml --repo SckraT/OpenSCL4 --ref <branch>
gh workflow run test-android.yml --repo SckraT/OpenSCL4 --ref <branch>
```

Android instrumentation (`connectedX86_64DebugAndroidTest`) is manual; CI does not run it.

Use `gh pr checks <number> --repo SckraT/OpenSCL4 --watch` for a PR or `gh run watch <run-id> --repo SckraT/OpenSCL4 --exit-status` for a manual run. Check the revision against the submitted SHA using `gh pr view <number> --repo SckraT/OpenSCL4 --json headRefOid` or `gh run view <run-id> --repo SckraT/OpenSCL4 --json headSha`. Report queued and running checks as pending. The CI gate passes when the applicable checks succeed for that SHA.

## 7. Interface check on Windows

`scripts/ui.ps1` drives the running desktop window instead of hand-written automation:

```powershell
pwsh scripts/ui.ps1 -Action rect                        # where the window is, in physical pixels
pwsh scripts/ui.ps1 -Action click -X 1430 -Y 140        # coordinates are window-relative
pwsh scripts/ui.ps1 -Action shot -Out .local/page.png -Width 1200 -Height 760
pwsh scripts/ui.ps1 -Action wheel -X 600 -Y 400 -Delta -480
pwsh scripts/ui.ps1 -Action key -Key PAGE_DOWN
```

It makes the process DPI aware before reading any coordinate. Without that a 125% display reports every window rectangle 1.25 times too small, so clicks land beside their target and appear to do nothing at all. It also focuses the window through `AttachThreadInput`, because `SetForegroundWindow` alone is refused while another process owns the foreground.

Capture cropped: the window is 1600×1072 on a typical display, and a full capture costs an agent far more to read than the region it needs.

Done when the capture shows the state you meant to reach, not merely that a command exited 0.

### Windows tray

For commands shared by the tray and main window, use `cargo test --locked -p openscq30-desktop --lib` for a narrow check. A full Desktop package run on the same SHA with the same features already covers these tests. Verify [actions across surfaces](../../../docs/agents/testing-standards.md#actions-across-surfaces) through the requested backend. Check the actual retry and outbound frames, including a refusal or a no-op.

For Windows shell acceptance, check whether the assigned checkout includes `scripts/tray-panel-check.ps1`. Inspect its parameters and use a build from the reviewed SHA. Run only the requested paths. Use a debug build and an isolated evidence directory for virtual devices.

```powershell
pwsh scripts/tray-panel-check.ps1 -Device A3954 -EndWith menu -Language ru -Theme dark -ExePath $exe -OutDir $evidence
```

Set `$exe` and `$evidence` to the actual paths before running. Record the source SHA, executable hash, device, responder, exit action, locale, theme and observed actions. Separate headless tests, shell input and device evidence. If the script or a Windows session is unavailable, report the missing coverage and run the available backend checks.

## Traps

- For a headless CLI check, select `-p openscq30-cli`. Both `cargo test --workspace` and `just test` also build the Slint desktop client.
- A green narrow loop does not cover `android/app/`: Kotlin-only changes need the Gradle unit tests, and instrumentation only covers them on a device or emulator.
- The pinned toolchain (`.build-tool-versions`, `rust-toolchain.toml`) is part of the gate: reproduce CI with it rather than the newest system defaults.
