# OpenSCL4

## Start in the target checkout

- Confirm the repository, branch, base and head SHA, worktree status and requested client entry point. Read this checkout's instructions and issue acceptance criteria. A local plan or a different checkout can describe another migration stage.
- Before exploring, follow [domain rules](docs/agents/domain.md), use the Russian terms in [GLOSSARY.md](GLOSSARY.md) and read the relevant [ADRs](docs/adr/). Report conflicts with accepted decisions.
- For implementation and review, use [review standards](docs/agents/review-standards.md). For commands, generated documentation and host requirements, use [openscl4-checks](.agents/skills/openscl4-checks/SKILL.md) and [development](docs/development.md).
- For delegated tasks, parallel branches, integrated review or a handoff, follow [agent workflow](docs/agents/agent-workflow.md). Preserve unrelated edits. Work only in the assigned checkout.

## Choose the path before editing

Trace a user action from the caller to its device session and back. Verify the change through that same path. [Migration boundaries](docs/development.md#device-control-during-the-migration)

| Work                                                 | Starting point                                                                                                                                                                                                                  |
| ---------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| New model behavior, packets, confirmation, reconnect | [Modular architecture](docs/architecture/overview.md) and [device-protocol](.agents/skills/device-protocol/SKILL.md). Start in `core/crates/`.                                                                                  |
| Shared presentation, setting availability, presets   | `lib/src/client/` and the model/session contract. Keep shared rules in Rust.                                                                                                                                                    |
| Android                                              | `android/app/` for Kotlin, Compose, Room and the service lifecycle. `android/src/modular/` for the UniFFI adapter. Check the [Android route](docs/architecture/overview.md#android) and [interface](docs/android-interface.md). |
| Desktop                                              | Reuse the existing Slint window. `desktop/src/pilot/` binds `--desktop-pilot` to the modular session. Trace the default path separately.                                                                                        |
| CLI                                                  | `openscl4 device` and the applicable `pilot` scenario use the modular session. Test command output, types and exit codes.                                                                                                       |
| Explicit legacy compatibility                        | `lib/src/devices/` and `OpenSCQ30Device` describe the older protocol path and supply reference behavior. Keep the requested fix scoped to its consumer.                                                                         |

Preserve working release paths during migration. Switching defaults and removing legacy code are separate acceptance decisions ([#278](https://github.com/SckraT/OpenSCL4/issues/278), [#279](https://github.com/SckraT/OpenSCL4/issues/279)). Shared client rules, storage and public identities can outlive a driver.

## Implementation and evidence

- Use `tdd` for behavior changes and `rust-best-practices` for Rust. For a regression, demonstrate the failing scenario on the original code and the passing result after the fix.
- Keep `SessionMachine` deterministic and free of I/O. `SessionRunner` executes effects. Clients share a `SessionHandle`. Keep `#![forbid(unsafe_code)]` in the portable core.
- Treat confirmed device state, an outstanding request and its terminal result as separate facts. `Accepted` reports receipt of an action. `Applied` requires confirmed state. Check [write and interruption cases](docs/agents/testing-standards.md#session-writes) for commands, retries and concurrent clients.
- Use `uniffi-boundary` for exported Rust types, Kotlin bindings and callbacks. Keep the existing Android UI and service ownership. Test actual generated calls when claiming end-to-end coverage.
- For parity, transport fixtures, diagnostics or hardware, follow [testing standards](docs/agents/testing-standards.md). Keep addresses, serials, secrets, private paths and unrelated windows out of public evidence.
- For Slint changes use `slint` and [use-openscl4-ui-kit](.agents/skills/use-openscl4-ui-kit/SKILL.md). Read [UI kit](desktop/ui/UI_KIT.md), [guide](desktop/ui/GUIDE.md) and [donor record](desktop/ui/SOURCE.md) before changing the window. `gui/` is the historical libcosmic client.
- For packaging and release gates read [build and release](docs/build-release.md). For names, attribution and inherited assets read [upstream history](docs/history/upstream.md).

## Tracking and handoff

- Use GitHub Issues in `SckraT/OpenSCL4` for tasks and specs. Before working with tickets read [issue tracker](docs/agents/issue-tracker.md). Before triage read [triage labels](docs/agents/triage-labels.md). Use one `bug` or `enhancement` label and one canonical state label.
- Use [code-review](.agents/skills/code-review/SKILL.md) on the integrated diff and `pr` for the handoff. State the tested SHA, checks, unresolved findings and unverified environments.
- DSH hands off a draft with `Refs` for Codex review. Leave merge, issue closure and release decisions to the owner or explicitly authorized coordinator.
