---
name: device-protocol
description: "Add or verify Soundcore models, packet formats, capabilities, device writes and acknowledgements. Choose the modular SessionHandle route or an explicitly requested legacy path."
---

# Soundcore device protocol

## Choose the entry point

Trace the issue's caller on this branch. Start new device behavior in the [modular path](../../../docs/architecture/overview.md#modular-path). Use legacy packets as independent references. Follow the [legacy route](#legacy-route) for a requested release-path change. If shared settings change, check every affected consumer.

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

## Legacy route

Use [device development](../../../docs/device-development.md) and the existing driver family for explicit legacy work. For a setting on an existing model, skip registration. Read through `OpenSCQ30Device`, subscribe with `watch_for_changes` and write with `set_setting_values`. Reproduce through the release entry point.

### Register a legacy model

- Add the variant to `DeviceModel` in `lib/src/device_model.rs`.
- Add its name to the English catalog `lib/i18n/en/openscq30-lib.ftl`.
- Add match arms in `device_registry` and `demo_device_registry` in `lib/src/devices/device_model.rs`.

Done when `cargo run -q --locked -p openscq30-cli --bin openscl4-cli -- list-models --json` contains the new model.

### Implement legacy state and packets

Create the module under `lib/src/devices/soundcore/<model>/`, following a neighbouring device:

- State struct with `#[derive(Has, Clone)]` (see `lib/src/devices/soundcore/a3035/state.rs`).
- State update packet implementing `Default`, `InboundPacket` and `OutboundPacket`; the `OutboundPacket` implementation is what demo devices replay.
- Conversion from the state update packet into the state struct.
- The `soundcore_device!` macro, with settings added through its builder. Category order in the UI follows the first builder call that adds a category, so order the calls deliberately.

Done when a demo device for the model connects, reads its settings, and writes one setting back.

## Shared client rules

Availability, grouping, battery interpretation, sound-mode scales, equalizer validation, quick toggles and preset matching live in `lib/src/client/` and are consumed by both clients. When a shared rule changes, update `lib/tests/fixtures/client_rules.json` and the contract tests in `lib/src/client/contract_tests.rs`; both sides of the Android boundary are checked against that fixture.

Done when the fixture, the Rust contract tests and the Kotlin side agree.

## Additional library and CLI checks

```sh
cargo test --locked -p openscq30-lib
cargo clippy --locked -p openscq30-lib -p openscq30-desktop --all-targets -- -D warnings
```

For CLI changes, set `TEMP_DB` to a fresh temporary database path in your shell and exercise a supported demo device with that isolated database. Check the actual session path separately from legacy driver tests.

```sh
cargo run --locked -p openscq30-cli --bin openscl4-cli -- list-models
OPENSCQ30_DATABASE_PATH="$TEMP_DB" cargo run --locked -p openscq30-cli --bin openscl4-cli -- paired-devices list
```

The CLI's default database is the legacy `openscq30` directory; set `OPENSCQ30_DATABASE_PATH` whenever you test so current desktop data is untouched. Also verify the requested client against the [testing standards](../../../docs/agents/testing-standards.md).

## Invariants

- The device is the source of truth. Keep acknowledged actions distinct from readable settings.
- "The preset was applied successfully" and "current settings match the preset" are different states; the applied mark lasts only for the current connection and clears on disconnect.
- Native types and Kotlin wrappers move together; setting values still cross the UniFFI boundary as JSON.
- One-earbud TWS states gate some settings; enforce availability in the shared client rules, not inside a single client.
- Use `tdd` at the boundary that exposes the failure. Cover packet parsing with model tests and request ordering with `SessionHandle` tests.
