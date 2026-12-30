---
name: device-protocol
description: "Add or verify Soundcore models, packet formats, capabilities, device writes and acknowledgements. Trace session behavior through SessionHandle, model codecs and virtual transport."
---

# Soundcore device protocol

## Choose the entry point

Trace the caller through the [modular path](../../../docs/architecture/overview.md#modular-path). Use recorded packets and [archived sources](../../../docs/architecture/overview.md#historical-evidence) as independent references. If shared settings change, check every affected consumer.

## Establish evidence

- Pin the code, firmware, layout, variant and supported state. Look in [core/data](../../../core/data/README.md), the existing driver and the [parity matrix](../../../docs/model-parity-1.2.md).
- Record source revision, masked offsets, direction, opcode, body length, full frame length and expected outcome. Distinguish measured, legacy-derived and reconstructed data. Keep unknown fields intact.
- Use virtual devices for reproducible tests. For an authorized capture, change one setting at a time and restore it. See [evidence rules](../../../docs/agents/testing-standards.md#provenance-and-acceptance) and [device development](../../../docs/device-development.md).

## Modular route

1. Reproduce the missing behavior or defect through the public `SessionHandle` using [mock transport](../../../transports/mock/). Compare transmitted bytes to an independent vector and the result to a separate incoming reply. Include failure or refusal before writing.
2. Check [registry](../../../core/crates/models/src/registry.rs), family codecs and [capabilities](../../../core/crates/models/src/capabilities.rs). Extend only the measured model/variant. Keep framing in `core/crates/protocol` and unknown layouts safe for read-only access.
3. Trace typed commands through [session](../../../core/crates/session/src/). Keep pre-read, queue order, acknowledgement, read-back and interruption decisions in the Sans-IO machine. Reuse existing runner effects. Test [late ACK and disconnect](../../../docs/agents/testing-standards.md#session-writes) with controlled time.
4. Expose confirmed settings or write-only actions through the shared catalog and the requested client adapter. Check Android through generated UniFFI calls when in scope. Preserve sibling models' settings, single-earbud restrictions and unrelated EQ or mode fields.
5. Update the affected fixture records, evidence references and matrix on the assigned integration branch. Run [core, pilot and parity checks](../openscl4-checks/SKILL.md). An isolated CLI demo alone cannot establish Android acceptance.

## Register a model

Follow the [device guide](../../../docs/device-development.md#register-and-test-the-model). Keep saved model identities stable and supply the [English catalog label](../../../lib/i18n/en/openscq30-lib.ftl). Verify that [discovery](../../../lib/src/discovery/rules.rs) resolves the exact code to the registered driver and that the [public catalog](../../../lib/src/device_model.rs) includes the new model. Regenerate both READMEs with `bash scripts/generate-readme`.

## Shared client rules

Availability, grouping, battery interpretation, sound-mode scales, equalizer validation, quick toggles and preset matching live in `lib/src/client/` and are consumed by both clients. When a shared rule changes, update `lib/tests/fixtures/client_rules.json` and the contract tests in `lib/src/client/contract_tests.rs`; both sides of the Android boundary are checked against that fixture.

Done when the fixture, the Rust contract tests and the Kotlin side agree.

## Additional library and CLI checks

```sh
cargo test --locked -p openscq30-lib
cargo clippy --locked -p openscq30-lib -p openscq30-desktop --all-targets -- -D warnings
```

For CLI changes, set `TEMP_DB` to a fresh temporary database path in your shell and exercise a supported demo device with that isolated database. Exercise the public command as well as the virtual pilot.

```sh
cargo run --locked -p openscq30-cli --bin openscl4-cli -- list-models
OPENSCL4_DATABASE_PATH="$TEMP_DB" cargo run --locked -p openscq30-cli --bin openscl4-cli -- paired-devices list
```

The CLI's default database is `<config>/openscl4/cli/database.sqlite`; historical databases require an explicit import, never automatic selection; set `OPENSCL4_DATABASE_PATH` whenever you test so current desktop data is untouched. Also verify the requested client against the [testing standards](../../../docs/agents/testing-standards.md).

## Invariants

- The device is the source of truth. Keep acknowledged actions distinct from readable settings.
- "The preset was applied successfully" and "current settings match the preset" are different states; the applied mark lasts only for the current connection and clears on disconnect.
- Update typed UniFFI records and Kotlin mappings together. Check the `write_setting` JSON payload. Regenerate the bindings and check the standard service path.
- One-earbud TWS states gate some settings; enforce availability in the shared client rules, not inside a single client.
- Use `tdd` at the boundary that exposes the failure. Cover packet parsing with model tests and request ordering with `SessionHandle` tests.
