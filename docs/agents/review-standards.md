# Review standards

Sources for the **Standards** axis of `code-review`. Read the cited file before reporting a violation; this document lists what this repository actually holds reviewers to.

## Read before judging

- `AGENTS.md` (imported by `CLAUDE.md`) — current project boundaries and which client is the release target.
- [Development](../development.md), [release](../build-release.md), [protocol](../device-development.md) and [Android interface](../android-interface.md) guides for current procedures. Use [archived reports](../history/archive.md) only to verify the recorded revision.
- [Architecture](../architecture/overview.md), [testing standards](testing-standards.md) and [agent workflow](agent-workflow.md) for the applicable route, evidence and handoff.
- `docs/adr/` — accepted decisions; cite the ADR number when a change contradicts one.
- `GLOSSARY.md` — domain vocabulary (Russian); use its terms in findings.
- `Cargo.toml` `[workspace.lints.clippy]`, `rust-toolchain.toml`, `.editorconfig`, `justfile`.

## Tooling already enforces this — do not report it

- `cargo fmt --check`; ktlint with `.editorconfig` (`android_studio` style, 120 columns, trailing commas); Prettier for Markdown; `shellcheck`.
- `cargo clippy --all-targets -- -D warnings` (tests included) with the workspace lint set (`use_self`, `cloned_instead_of_copied`, `map_unwrap_or`, `try_err`, `get_unwrap`, `assertions_on_result_states`, and the rest of `[workspace.lints.clippy]`).
- `python3 -m unittest discover -s scripts/tests` for README, release scripts, workflow checks, matrix references and provenance.
- `cargo test -p openscl4-desktop`: every `@tr` string is translated (static window text to every language, model catalog strings to Russian), with the same placeholders and the same named systems (Windows, Linux), and `ms-settings:` stays out of `desktop/ui`.
- The Rust type checker and the generated UniFFI headers.

A finding must name something the tools cannot decide. Run the gate first; "formatting" or "clippy would complain" is not a finding.

## Project rules (cite the source)

**Shared behavior.** Availability/grouping rules, battery interpretation, sound-mode scales, equalizer validation, quick toggles, preset matching and the mapping from each model to its device art and kind (`lib/src/client/device_art.rs`) live in `lib/src/client/` and are consumed by both clients (`docs/development.md`, ADR-0001). Duplicating them in `android/app/` or `desktop/src/` is a violation; the illustration files, platform transport, permissions and UI lifecycle staying platform-specific is not.

**Device state.** The device is the source of truth. Trace the client through its [session handle](../../core/crates/session/src/runner.rs). `subscribe()` exposes the most recent snapshot. Check the completion of the dispatched command separately. An intermediate snapshot can be skipped. A cached copy that can drift from the device is a finding. Distinguish successful preset activation from a match with current settings. The applied mark clears on disconnect ([glossary](../../GLOSSARY.md)).

**Modular ownership.** Trace the requested entry point. Keep wire formats and admission in the models and session, async effects in the runner, client rules in shared Rust and platform lifecycle in the client. A modular surface reuses its owner's session. A second connection, legacy fallback or simulated device after a real connection fails violates that boundary. [Architecture](../architecture/overview.md)

**Request identity.** Associate terminal outcomes with the operation and current connection. A matching value or opcode alone cannot identify a request. Handle skipped `watch` revisions and either ordering of result and snapshot. Preserve newer confirmed data and release pending state for the correct request. Revalidate target and saved record at execution and retry. A same-name replacement cannot inherit an old application mark or queued write. [Concurrency and retries](testing-standards.md#session-writes)

**Shared contracts.** Compare changed test expectations with the base revision and the agreed scope. Trace a changed result through affected models, clients and error messages. Flag an unapproved behavior change even when the new assertions pass. Cite the operation, old and new results and the missing decision or regression test. [Shared contract checks](testing-standards.md#shared-contracts)

**Retry across surfaces.** An enabled retry must target the displayed failed operation. A newer unrelated notice cannot silently disable it or redirect the command. If the operation is no longer valid, remove or disable the action or explain the refusal. [Cross-surface scenarios](testing-standards.md#actions-across-surfaces)

**Session ordering.** In the modular core, resolve conflicts between quick presets and pending live EQ by order of acceptance within the session, including calls through cloned handles. A valid preset with EQ supersedes earlier unsent live EQ. A preset without EQ keeps the pending curve. Live EQ accepted after a preset waits until the preset finishes, including confirmation of its fields. [Session contract](https://github.com/SckraT/OpenSCL4/issues/137#issuecomment-7133425212)

**Session confirmation.** Report a write to a readable setting as applied once fresh device state from the current connection matches the request. When a preset stops after confirming a field, return the independently confirmed snapshot and the typed cause. Keep the last confirmed snapshot available after link loss. A new connection accepts writes after fresh synchronization. Retrying an interrupted write takes a new user action. [Session contract](https://github.com/SckraT/OpenSCL4/issues/137#issuecomment-7133425212)

**Receipt and interruption.** An attributable ACK for an action with no readable result means `Accepted`. Keep the actual value unknown. Do not infer success from a cache or let an old empty ACK confirm a new write. Distinguish pre-send refusal, possible transmission without confirmation and disconnection using the operation's contract. A new connection cannot inherit a prior generation's ambiguous ACK. Check both the typed result and the user-facing message. [Late ACK regression](testing-standards.md#late-ack-regression)

**Session write admission.** Enable writes once the session identifies a driver and receives a fresh response in that driver's measured state layout. Require the measured layout for the read before a write and for read-back. Distinguish an explicit unknown or conflicting identity from an unavailable identity. An unavailable identity permits discovery from measured state for models with evidence for that path. An unknown model or incompatible initial state leaves the session read-only with safe reads, sanitized diagnostics and typed rejection before transmission. Ignore unrelated frames during an active command, preserving the confirmed state and reply deadline until a matching response or timeout. [Parity criteria](https://github.com/SckraT/OpenSCL4/issues/141#issuecomment-7134509776)

**Write validation.** In the modular core, validate model capabilities and the wire range of every requested EQ gain before writing any field of a quick preset. Reject unsupported live EQ and out-of-range gains at submission. Use typed errors and preserve the current settings on these validation failures.

**Model write evidence.** Verify the outbound command and the outcome separately. Confirm the outcome with device read-back or an independent measured response. Record the fixture's source revision or capture reference, known model and firmware, and how device and peer identifiers were masked. In the virtual transport, apply the write's documented effects and preserve unrelated settings. [Parity criteria](https://github.com/SckraT/OpenSCL4/issues/141#issuecomment-7134509776) · [Capture provenance](../../core/data/README.md)

**Evidence boundaries.** Verify body length independently of framing. Distinguish reconstruction, capture replay and physical acceptance. Require an actual generated Kotlin call through the bridge for an end-to-end Android claim. A scripted success proves only the caller's handling of that result. Keep negative cases and parity denominators, cite the decision for each exception and test failure injection independently of the happy path. [Testing standards](testing-standards.md)

**Diagnostics.** Verify explicit consent, capture ownership and the connection generation against [ADR-0005](../adr/0005-diagnostics-probes.md). Check [export policy](../architecture/diagnostics-export.md) separately from state decoding. Review the decoded archive for leaked identifiers and raw bytes from layouts without export approval.

**Native boundary.** Update typed UniFFI records and Kotlin mappings together. Verify the JSON payload for `ModularSessionService::write_setting` and regenerate bindings for exported API changes. For virtual writes, exercise `SessionHandle` through the mock transport. Check the transmitted frame against an independent reference and verify the result from the responder's reply. [Testing standards](testing-standards.md)

**Data and text.** `lib/src/storage/` owns persisted data; Room changes keep the checked-in `android/app/schemas` JSON and migration tests for old data. User-visible text comes from i18n resources (`lib/i18n/*/openscl4-lib.ftl`, Android resources), not hardcoded English.

**Desktop platforms.** The Slint client ships on Windows and Linux. Text that names the system, its settings or where a device is paired gives each platform its own wording through `AppState.linux`, and system settings pages open through `desktop/src/system_settings.rs` (`docs/development.md`). Windows-only wording or behaviour reachable on Linux, or the reverse, is a violation.

**Identity and release.** Preserve `io.github.sckrat.openscl4`, signing identity, existing data and side-by-side installation with the original application. Use OpenSCL4 for active packages and names by role for internal operations. Follow [ADR-0003](../adr/0003-separate-application-identity.md) and the [operation glossary](../../GLOSSARY.md#состояние-и-операции). A stable release has one revision, product version and tag. A platform hotfix increments the patch version and rebuilds all platforms under [ADR-0002](../adr/0002-one-version-one-revision.md). Keep keys, passwords and signing archives out of commits and review output.

**Documentation.** Compare commands, package names, operation names and paths to the reviewed SHA. Verify links and section anchors, both [README templates and generated outputs](../development.md#documentation-and-model-catalog), and the [parity evidence](../architecture/parity.md) behind any replaced guide. Cite archived artifacts by original commit, source path and section. Preserve the independent baseline when changing a validator.

**Vendored skills.** On addition or update, verify the applicable upstream license at the copied revision. Record the source and revision, full license text and required copyright notices in the license registry. [Third-party licenses](../../.agents/THIRD_PARTY_LICENSES.txt)

## Classifying findings

- **Violation** — the diff contradicts a rule above or a cited document. Quote the rule and the line.
- **Judgement call** — a design smell the repo has no explicit position on. State it as a possible refactor, never as a breached standard.
- **Out of scope** — taste with no repo rule behind it. Leave it out; do not invent standards.

When a standard changes, update the file that owns it and this list together.
