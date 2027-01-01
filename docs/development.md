# Developing OpenSCL4

Choose the client in the [architecture overview](architecture/overview.md). Each route follows startup to a device session and its first check.

- [Desktop](architecture/overview.md#desktop) · [Windows setup](build-windows.md) · [Linux setup](build-linux.md)
- [Android](architecture/overview.md#android) · [Android setup](build-android.md) · [Android validation](android-interface.md#validation)
- [CLI](architecture/overview.md#cli) · [Virtual device examples](#device-control) · [Settings contract](#cli-settings-contract)

See the [README](../README.md) for product scope and the [release guide](build-release.md) for packaging and acceptance.

## Boundaries and device state

The device is the source of truth. Use the confirmed state from `SessionHandle` to display a setting or match a saved preset. A successful activation belongs to the current connection. The saved preset persists. Changing a setting can change the match without changing the last successful activation.

- Put model and protocol changes in `core/crates/`. Keep the independent examples and their provenance when changing a decoder or command. Follow the [protocol guide](device-development.md) and [session command rules](architecture/session-commands.md).
- Put shared availability, grouping, battery interpretation, sound-mode scales, equalizer validation, quick toggles, preset matching and device art selection in [the client library](../lib/src/client/). Keep persistence in [storage](../lib/src/storage/).
- Keep illustrations, platform Bluetooth access, permissions and UI lifecycle in the clients. When changing a UniFFI record, update the Kotlin wrapper and regenerate the bindings through Gradle. Check [the shared behavior fixtures](../lib/tests/fixtures/client_rules.json) on both sides of the Android boundary.
- For a change to diagnostics, check [ADR-0005](adr/0005-diagnostics-probes.md) and the [export rules](architecture/diagnostics-export.md) before touching capture, preview or ZIP output.

See the [glossary](../GLOSSARY.md) and the [shared behavior decision](adr/0001-compose-slint-shared-behavior.md) for the meaning of client operations.

## Device control

Start with a virtual device. Run these commands from the repository root. `openscl4-cli` uses the same subcommands as the public `openscl4` executable and builds without Slint. Starting `openscl4` without arguments opens the desktop window.

```sh
cargo run --locked -p openscl4-cli --bin openscl4-cli -- scenario --help
cargo run --locked -p openscl4-cli --bin openscl4-cli -- scenario --mock-model A3954
cargo run --locked -p openscl4-cli --bin openscl4-cli -- scenario --mock-model A3954 --cycle-mode
cargo run --locked -p openscl4-cli --bin openscl4-cli -- scenario --mock-model A3954 --cycle-settings
cargo run --locked -p openscl4-cli --bin openscl4-cli -- scenario --mock-model A3062 --cycle-peers --peer-index 1
cargo run --locked -p openscl4-cli --bin openscl4-cli -- scenario --mock-scenario one-connected-peer --cycle-peers --peer-index 2
```

`scenario` uses a fresh session without adding a device to the CLI database. Use `--mock-scenario unknown-identity` or `--mock-scenario incompatible-state` in place of `--mock-model A3954` to check the read-only response. Find model-specific cases and expected frames in [the CLI tests](../cli/tests/) and [protocol data](../core/data/README.md).

For a read on Windows or Linux, replace the mock selection with `--bluetooth "soundcore Liberty 4 Pro"` using the connected device's exact name. Omit all cycle and reset options for discovery. Before a hardware write, follow the [review standards](agents/review-standards.md), record the starting state and check the model's prerequisites. Keep both earbuds connected for stereo operations.

- `--cycle-mode` and `--cycle-settings` try to restore the starting values. Check the fresh read after each command, including restoration. A lost connection can leave the setting changed. Reconnect and read the state before deciding what to do next. Never replay an interrupted write automatically.
- `--cycle-peers` needs the zero-based `--peer-index` of a disconnected entry from `dualConnectionsPeers`. Look up the index on the actual device. A virtual example's index applies only to its fixture. Confirm connectivity from a fresh list at each step. `peerCycle.restored` is `true` only after a confirmed disconnect. A failed or skipped restore is `false`, even if the peer has disconnected itself. A peer that connected itself before the connect frame leaves the result `null`. Inspect `connectError`, `restoreError` and the exit code.
- `--reset-buttons` is an explicit, irreversible reset to device defaults. Only an acknowledgement is available. Exclude it from a routine cycle.

### CLI settings contract

`device` opens a saved record. To exercise registration and ordered operations without Bluetooth, point `OPENSCL4_DATABASE_PATH` at a new temporary file before running the following example. The device record uses the catalog model name while `scenario` takes a short model code.

```sh
cargo run --locked -p openscl4-cli --bin openscl4-cli -- paired-devices add --mac-address 00:00:00:00:00:00 --model SoundcoreA3954 --demo
cargo run --locked -p openscl4-cli --bin openscl4-cli -- device --mac-address 00:00:00:00:00:00 list-settings --json
cargo run --locked -p openscl4-cli --bin openscl4-cli -- device --mac-address 00:00:00:00:00:00 setting \
  --set wearingDetection=true --get wearingDetection \
  --set wearingDetection=false --get wearingDetection
```

- `list-settings --json` groups settings by `categoryId`. Each entry has a `settingId` and `type`, plus `setting` parameters when applicable. Preserve the `--no-categories` and `--no-extended-info` forms. A newly connected device can report different settings.
- `setting --json` returns an array of `{settingId, value: {type, value}}` entries. Write results go to stderr. Keep stdout machine-readable. Exit code 0 means every requested operation succeeded. A failed operation exits 1. Reject unsupported settings before transmission and stop subsequent writes.
- On A3954, `ambientSoundMode` restores the last confirmed strength of the selected mode. Transparency occupies positions 1–5, normal 6 and noise cancellation 7–11. A write that fails confirmation can still publish a new measured position. Use that position on the next change.
- On D1301, `autoSwitchOnceAsleep` confirms the enable flag before changing the post-sleep action. Report a partial change if the second step fails. `KeepAudio` disables the feature and retains the action. The CLI accepts `--set alarm1Repeat=Sunday,Monday` in `device … setting`. Desktop displays the confirmed days as information.
- Key saved equalizer profiles by the confirmed model, including a D1202C discovered through a saved D1202 record. Load profiles only for profile operations. A damaged profile must leave unrelated settings usable. Close the session and transport on all exits.

Run `cargo test --locked -p openscl4-cli --test device` for the [model, JSON and failure cases](../cli/tests/device.rs).

#### Catalog exceptions

The [parity matrices](architecture/parity.md) use the following decisions as evidence. Keep the matching matrix entries up to date if a decision changes.

- CLI identification fields are restricted. Only the model and firmware are published. Raw serial numbers and Bluetooth addresses have no settings entry.
- Keep `dualConnectionsDevices` out of the public settings catalog because the peer list publishes Bluetooth addresses. Use the dedicated peer operations for connection management.
- Desktop device cards follow the same privacy policy, with no address, serial or Bluetooth name on a card.
- A3955 `immersiveExperience` is acknowledgement-only with no readable state. [Android exposes it as an action](../android/src/modular/parity_a3955_tests.rs). Desktop and CLI omit it from the shared catalog. A3031 and A3951 report side tone in their state, but the [CLI supports neither reads nor writes](../cli/tests/device.rs) for `sideTone`.
- The A3951 sub-mode selects stay unexposed. The separate identity block echoes values but supplies no selection command. Raw protocol frames are not decoded as user settings.

#### Local data

The CLI stores saved devices, equalizer profiles and quick presets in `<config>/openscl4/cli/database.sqlite`. Desktop has its own data directory. The CLI does not auto-import an earlier installation. To migrate deliberately, select an unused destination with `OPENSCL4_DATABASE_PATH` and pass the source file to the public command.

```sh
openscl4 import-database /path/to/old/database.sqlite
```

The import takes a SQLite snapshot including committed WAL changes, then validates the schema and records before publishing the database. It leaves the source untouched and refuses to replace an existing destination. An interrupted import before publication cannot activate a partial database.

## Desktop translations

Translate `@tr("…")` sources in `desktop/ui/` through `desktop/translations/<language>/LC_MESSAGES/openscl4-desktop.po`. Static text needs a non-empty translation in every language. For model terms from `messages.slint` and `components/localized.slint`, Russian is required and other languages can fall back to English. A string also used by a static component follows the stricter rule.

Run `cargo test --locked -p openscl4-desktop --test translations`. [The test](../desktop/tests/translations.rs) checks placeholders, line breaks, operating system names, plural forms and obsolete entries. Register a new model-sourced file in `CATALOG_FILES`.

## Library translations

Translate `fl!` identifiers and `#[translate]` variants in `lib/i18n/<language>/openscl4-lib.ftl`. Fluent falls back to English. Run `cargo test --locked -p openscl4-lib --test i18n` to detect gaps that fallback can hide.

- Keep [the measured gaps](../lib/tests/i18n.rs) in `KNOWN_MISSING` in sync when closing them. Each identifier needs an English source.
- Match the Russian wording for shared English concepts in Fluent and gettext. Update the shared concept count when adding a term and remove resolved exceptions from `KNOWN_DIFFERENT_WORDING`. Check placeholders and plurals separately.

## Desktop UI kit

Use the [UI kit contract](../desktop/ui/UI_KIT.md) to choose theme tokens, responsive layout, accessibility state and shared controls. Follow the [implementation guide](../desktop/ui/GUIDE.md) and [agent workflow](../.agents/skills/use-openscl4-ui-kit/SKILL.md). Preserve [the source record](../desktop/ui/SOURCE.md) for inherited components.

Select Windows or Linux wording for system settings and pairing through `AppState.linux`. Open the corresponding pages through [the platform settings handler](../desktop/src/system_settings.rs). Check both paths when changing system actions.

For a debug build on Windows, run `./scripts/desktop-app-check.ps1 -Language en -WindowLayout` from PowerShell and repeat in Russian with `-Language ru`. Use `-SettingsOnly` to focus on Settings and the sidebar. Run `-FocusOnly` or `-TrayOnly` separately. Keep the pointer guard enabled. If it interrupts automation, report which checks remain pending.

## Checks

### Client isolation

Run `bash scripts/check-modular-clients.sh` from the repository root on Linux. It exports the committed **HEAD** into a temporary directory, so commit the changes being checked first. It needs Git, Bash, tar, Python 3.11 or newer, Desktop build dependencies and D-Bus. See [the test workflow](../.github/workflows/test.yml).

The check verifies client boundaries, parity, fixture provenance and the source archive. It runs Desktop tests on a private D-Bus session, checks CLI settings on a virtual device and compares the model catalog with the README. It needs no hardware or emulator.

Cargo unifies features across selected packages. Inspect the library, CLI, Desktop and Android graphs separately when changing a dependency. The boundary check includes a negative probe for disallowed dependencies under aliases.

```sh
cargo test --locked -p openscl4-lib --no-default-features
cargo check --locked -p openscl4-lib --all-targets --all-features
python3 scripts/check_cargo_boundaries.py
python3 scripts/legacy_boundary_check.py --check
```

### Release clients

With the relevant host dependencies installed, run the following from the repository root. On Windows, use `python` for `python3`. On Linux, run Desktop tests under `dbus-run-session` to exercise single-instance behavior.

```sh
cargo test --locked -p openscl4-lib -p openscl4-desktop -p openscl4-android
cargo test --locked -p openscl4-cli
cargo clippy --locked -p openscl4-lib -p openscl4-desktop -p openscl4-android --all-targets -- -D warnings
cargo fmt --all --check
python3 -m unittest discover -s scripts/tests -v
python3 scripts/model_parity_surfaces.py --check
python3 scripts/model_parity_android.py --check --strict
```

- Use `--report` on either matrix script to diagnose gaps. The [surface gate](architecture/parity.md) and the [Android inventory](model-parity-android.md) have distinct scopes. The non-strict Android check allows tracked gaps and cannot establish release readiness.
- For modular core, transport, fixture and CLI scenario work, follow the [core checks](../.agents/skills/openscl4-checks/SKILL.md#2-full-core-and-scenario-gate) on Windows and Linux. For device writes or vendored skills, use the [review standards](agents/review-standards.md).
- In `android/` run `./gradlew :buildSrc:test testX86_64DebugUnitTest` or use `gradlew.bat` on Windows. Record [instrumentation](android-instrumentation.md) and [device checks](android-interface.md#validation) separately from host checks.
- From Windows, `bash scripts/check-desktop-linux.sh` runs Linux Desktop Clippy and tests under Docker. The `openscl4-desktop-linux` volume holds the build cache. Packaging and physical hardware need the separate [release checks](build-release.md).
- Install the optional staged-file checks once per clone with `bash scripts/git-hooks/install.sh`. The hook skips unavailable tools. CI runs its own checks and uses path filters. If a required check has no run for the commit, follow [the dispatch guide](../.agents/skills/openscl4-checks/SKILL.md#6-ci-dispatch-when-local-checks-are-not-enough).

### Windows notification area

If `Shell_NotifyIconW(NIM_ADD)` fails or Explorer cannot confirm the OpenSCL4 icon, check the integrity levels of OpenSCL4 and Explorer. Explorer at Medium integrity can reject registration from an executable built in a directory that assigns Low integrity to new files. Set `CARGO_TARGET_DIR` to a normal Medium-integrity build directory, rebuild the executable and pass it with `-ExePath`. See [Windows tray checks](../.agents/skills/openscl4-checks/SKILL.md#windows-tray).

## Documentation and model catalog

Edit `README.md.in` and `README.ru.md.in` together. The generator runs the headless CLI's `list-models --json`, filters out the development model, fills `@SUPPORTED_DEVICES_TABLE@` in each language and formats both READMEs. It needs Bash, Cargo, `jq`, `sd` and Prettier. From the repository root, run the generator and tests, then repeat generation to verify that the outputs stay identical.

```sh
bash scripts/generate-readme
python3 -m unittest discover -s scripts/tests -p test_readme.py
python3 -m unittest discover -s scripts/tests -p test_public_command.py
```

The [README images](images/) pair Windows and Android debug builds from [the same revision](https://github.com/SckraT/OpenSCL4/commit/d119ca47baa39282f0fd26562d7573db4a7021c5) with a virtual Liberty 4 Pro (A3954). [Issue #588](https://github.com/SckraT/OpenSCL4/issues/588) records capture sources and Glance widget previews. When refreshing the images, update the version and revision in both templates. Store new UI Automation runs in the ignored results directory and follow the [retention and publication procedure](evidence/screenshots.md#new-runs).

Send feature requests and bug reports to [OpenSCL4 Issues](https://github.com/SckraT/OpenSCL4/issues). Submit translation updates by pull request here.

## Historical material

- [Archived plans and acceptance reports](history/archive.md) and the [earlier walkthroughs](https://github.com/SckraT/OpenSCL4/blob/b8a90ab56cd0900a3b418b2d6a4684bc34c6e35a/docs/development.md#L15-L562) describe the revisions they tested. Reproduce earlier work on the recorded commit.
- [Historical evidence](architecture/overview.md#historical-evidence) and the [pre-removal comparison](https://github.com/SckraT/OpenSCL4/issues/278#issuecomment-8169048203) preserve protocol baselines. [Screenshot evidence](evidence/screenshots.md) resolves the paths in the [original capture notes](https://github.com/SckraT/OpenSCL4/blob/c21232befddb64b595785837c6a867d760cdddca/docs/development.md#L624).
- [Project history](history/upstream.md) records the origin of OpenSCL4 and components adapted from SoundcoreNext. Preserve copyright and license notices when editing inherited code. Keep release keys and local data out of Git.
