# Evidence for OpenSCL4 changes

Choose the smallest test that exposes the defect. Then exercise the [client entry point](../architecture/overview.md) named by the issue. [Commands and host checks](../../.agents/skills/openscl4-checks/SKILL.md) · [Review rules](review-standards.md)

## What each test proves

| Claim                             | Minimum evidence for that claim                                                                                                                                                         |
| --------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A conversion or rule works        | A unit test with explicit inputs and expected outputs, including limits.                                                                                                                |
| The packet matches a known format | Compare bytes against an independent golden vector. Verify framing and the payload separately.                                                                                          |
| A session handles a request       | Drive the public `SessionHandle` through `SessionRunner`. Assert transmitted frames, typed completion and the resulting confirmed view.                                                 |
| A client works virtually          | Exercise its actual command path against a virtual link. Identify every substitution, including scripted replies.                                                                       |
| A Kotlin write crosses UniFFI     | Call the generated session API from Kotlin through the Rust bridge and real session. Substitute the RFCOMM connector. Observe bytes and the result in Kotlin.                           |
| A UI interaction works            | Exercise the visible control with UIA or Compose instrumentation. State which callbacks, service and transport were real. A callback returning a canned result only tests presentation. |
| A physical device works           | Record the actual platform, model code, firmware, starting state, steps, result and restoration. Distinguish a live run from replay.                                                    |

A test can cover several levels. A mock that echoes the requested value can establish routing. Use separate input data to establish protocol correctness.

## Session writes

Exercise the relevant branches of the command contract with deterministic scheduling. For a bug, show the regression test failing on the old implementation and keep it passing after the change.

1. Record model, firmware or known variant, connection generation, target and initial confirmed state. Check unsupported capability, invalid input and stale selection. Count **write** frames separately from permissible probes or pre-reads.
2. Assert the exact outgoing opcode, payload, order and count. Verify preserved fields. For a readable value, compare to an independent fresh reply. Include unchanged, contradictory and missing replies. For `AlreadyInState` prove that no modifying frame was sent.
3. For an ACK-only action, prove that a matching ACK belongs to this request. A successful result is `Accepted`. Keep any unreadable current value unknown. Do not select a UI option from the last submitted value.
4. For missing confirmation, check the exact typed outcome and last confirmed state. Inject EOF before the write, after transmission while waiting, and after completion. Test `Disconnected`, `Closed` and I/O faults separately where mapped differently. Follow the operation's contract for a possible write. A test accepting either of two distinct outcomes cannot prove their distinction.
5. Exercise two commands on the same connection, both identical and different. Test a queued request, an explicit retry, unrelated commands, cancellation and reconnection. Assert one completion per request, resumed queue progress and no automatic replay.
6. Deliver snapshots and completions in both orders. Skip an intermediate `watch` revision, switch targets and deliver a late callback. A stale completion cannot clear the new pending operation. A newer confirmed snapshot must survive an earlier success.
7. For multi-field presets, check partial confirmation and the failing field. Edit, delete and recreate the selected record under the same name before dispatch or retry. Verify that an unrelated edit does not invalidate the correct selection.

### Late ACK regression

Use controlled virtual time. Hold only the first ACK and continue delivering all other frames, including pre-reads. Let the first command time out. Attempt the second write with the same opcode. Suppress its own ACK and deliver only the saved first ACK. If the second request is refused, inject the late frame anyway and assert no second write or success. Otherwise assert that the late frame cannot complete it successfully. Check recovery on a fresh generation.

For example, test A3955 `12 81` with MovieMode then GamingMode. A sleep around the entire receiver also stalls the next pre-read and can hide the bug. Do not increase deadlines to make the test pass.

## Shared contracts

When a fix changes shared admission, confirmation, errors or recovery, compare the affected public outcomes with the agreed contract on the base SHA. For a correction within a PR, also compare with the revision before the regression.

- Reproduce the target defect. Select a control operation or model using the same code that must keep its behavior. Check the affected Desktop, Android and CLI paths where they consume the result.
- For each changed expectation, identify the operation, previous and new outcome, and requirement authorizing the difference. Group equivalent cases. Preserve assertions for unaffected behavior. Raise any proposed expansion of scope separately.
- For example, an EOF fix for an ACK-only action needs a control for a readable setting interrupted during read-back. Verify each operation's exact error, transmitted frames, last confirmed value and recovery policy.

## Actions across surfaces

When multiple controls share a session, drive the relevant handlers through their common owner. Include the main window and tray on Desktop, or Compose and the affected notification, widget or quick setting on Android.

1. Fail a mode change from the tray. Apply an EQ-only preset successfully. Retry from the surviving window banner. Verify exactly one new attempt for the original mode, its expected outbound sequence and both displayed results.
2. Repeat with a preset that satisfies the failed request, a capability that disappears or a hidden control. Check which actions remain valid. A stale action must never write to another target or silently consume a click.
3. Overlap submissions from two surfaces, double-click retry, change the target or reconnect, and deliver an older completion last. Check command identity, pending state, visible feedback and frame counts. Exercise the applicable cases with controlled timing.

## Client boundaries

- **Android** — Test the bridge in Rust, the generated Kotlin API on the JVM and the visible action in Compose as distinct claims. Use `ModularSessionService.openReal` with a virtual connector as in [the gesture test](../../android/app/src/test/java/io/github/sckrat/openscl4/features/modular/A3931A3935GesturesEndToEndTest.kt). Take the setting and identity from the returned catalog and call `writeSetting` with its session token and revision. Verify success, refusal and interruption back across UniFFI. Check re-entry, handover, background recovery and surface actions when affected. Report JVM, Robolectric, emulator ABI/API and phone results separately.
- **Desktop** — Verify the requested launch path and shared UI. Where applicable check hidden-window actions, focus, pending state, retry and shutdown on the existing connection. Label headless geometry, actual Windows shell input and Linux shell behavior separately.
- **CLI** — Use an [isolated database and virtual device](../development.md#cli-settings-contract) for saved-device flows. Assert JSON shape, exit status, typed failure and transport closure. Exercise both public and headless help when changing arguments. Check other consumers of changed shared catalog entries.

## Provenance and acceptance

- Identify each oracle by source path, revision or capture reference, model, firmware when known, variant and masking method. Specify full frame length separately from body length, including checksum conventions. Validate the declared length against decoded fixture bytes. Record reconstructions and changed offsets explicitly.
- Keep MAC addresses, serials (including case serials), raw peer names and personal paths out of reports, UI dumps, logs and archives. Test with synthetic markers and check decoded archive contents and hex representations. Follow [ADR-0005](../adr/0005-diagnostics-probes.md) and the [diagnostic export rules](../architecture/diagnostics-export.md).
- Link each [parity claim](../architecture/parity.md) to an executable test or the approved evidence for that matrix. Before retiring a document, check references in ADRs, tests and matrix data, including literal text used as evidence. Verify [archived references](../history/archive.md) against their full source SHA. Keep denominators and negative cases. Test validator failures on altered copies. Only the owner can approve a scoped exception. `verified` describes the recorded method. A green matrix alone cannot establish hardware results or every failure path.
- The owner's available hardware is A3062, A3954 and A3949. P20i can cover the shared A3949 code for P25i/R50i. Record the actual unit and firmware tested. Preserve variant-specific fixtures. For other models use independent legacy references, sanitized captures and virtual tests unless a task explicitly requires hardware. Do not assume a connected device or permission for destructive writes.
- On hardware, record the initial state, restore reversible changes and check again after reconnect when required. Obtain explicit consent for destructive resets and report them separately. Mark unavailable checks as pending with the reason and the exact scenario still needed.
