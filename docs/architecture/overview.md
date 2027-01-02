# OpenSCL4 architecture

Desktop, Android and CLI control devices through the same modular core. Choose [Desktop](#desktop), [Android](#android) or [CLI](#cli) and trace one request through its session to the transport and back. The target, firmware and transport determine what a test can establish.

## Modular path

```text
Compose via UniFFI       Slint via feature bindings       CLI
         \                         |                      /
               shared Rust client rules and catalog
                              |
                         SessionHandle
                              |
                         SessionRunner <----> SessionMachine
                         /           \          decisions, queue, deadlines
                      LinkTx        LinkRx      protocol and model drivers
                         \           /
                        transport provider
```

| Responsibility                                                                  | Owner                                                                                                                                            |
| ------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| Provider and split link contracts                                               | [transport](../../core/crates/transport/src/)                                                                                                    |
| Frame boundaries, checksums and streaming decode                                | [protocol](../../core/crates/protocol/src/)                                                                                                      |
| Registry, capabilities, measured layouts, typed reads and write bodies          | [models](../../core/crates/models/src/)                                                                                                          |
| Command admission, ordering, deadlines, confirmation and reconnect policy       | [session](../../core/crates/session/src/). The Sans-IO machine consumes explicit inputs and time. The runner owns async I/O and timers.          |
| Safe probes and diagnostic exports                                              | [diagnostics](../../core/crates/diagnostics/src/) and [export policy](diagnostics-export.md) under [ADR-0005](../adr/0005-diagnostics-probes.md) |
| Stored modular profiles and migration                                           | [profiles](../../core/crates/profiles/src/). Keep filesystem work outside the machine.                                                           |
| Platform links and virtual devices                                              | [transports](../../transports/) for Windows, BlueZ and mock. The Android bridge adapts the platform socket.                                      |
| Shared availability, sound scales, EQ validation, groupings and preset matching | [client rules](../../lib/src/client/) and [ADR-0001](../adr/0001-compose-slint-shared-behavior.md)                                               |

Keep the portable crates free of OS dependencies and unsafe code. Admit writes only against an identified model and a recognized fresh layout. Preserve safe reads and typed refusals on unknown layouts. A UI control cannot expand the driver's capabilities.

Share the existing session across surfaces. Observe the latest snapshot through `watch` and consume the specific command completion for its outcome. Intermediate snapshots can be skipped. Use the connection generation, target and operation identity to reject stale activity. See the [session command routes](session-commands.md) and [testing standards](../agents/testing-standards.md).

### Identifying D1202 and D1202C

The two models share a serial format and a state layout. Discovery supplies a requested `ConnectTarget`. At each open the session clears the previous hint. After a successful open it reads [`TransportLink::service_uuid`](../../core/crates/transport/src/lib.rs) before splitting the link. A fresh identity or state probe must still confirm the family. A missing, unknown or generic serial-port UUID leaves a matching family response in `Unidentified(AmbiguousModel)`. The session rejects writes as `ReadOnly`.

- [Windows](../../transports/windows/src/lib.rs) returns the UUID from the same RFCOMM service used to open the socket. [BlueZ](../../transports/bluez/src/lib.rs) returns the UUID registered for the profile after connecting and accepting the selected device. Both require a usable service to open a link.
- [Virtual devices](../../transports/mock/src/virtual_device.rs) supply the responder model’s recorded UUID when available. Plain loopback and responders without a discriminator supply `None`.
- [Android RFCOMM](../../android/src/modular/rfcomm.rs) validates the peer address observed on the socket and the UUID selected by the connector. [Android exposes no independent UUID readback](../android-interface.md). A mismatch rejects the open. Contradictory family metadata may still select a socket, but the link withholds the discriminator. Only `AutoConnectCoordinator` initiates recovery.

## Desktop

1. Start `openscl4` without arguments. [Main](../../desktop/src/main.rs) delegates to [the entry point](../../desktop/src/entry.rs), which starts the [Slint window](../../desktop/ui/app.slint).
2. Selecting a device sends the open request to the [lifecycle worker](../../desktop/src/bindings/lifecycle.rs). It opens the saved target or an explicitly selected virtual device and owns the `SessionHandle`. The [window session](../../desktop/src/bindings/window_session.rs) orders the selection, open attempt and snapshots.
3. The window and tray submit commands to that session, even while the window is hidden. Keep native menus, placement and lifecycle platform-specific. See the [tray acceptance scope](https://github.com/SckraT/OpenSCL4/blob/8deca0437a59418d61a0ba61cec79b4a14c41895/docs/evidence/446-tray-panel-acceptance.md).
4. From the repository root, run `cargo test --locked -p openscl4-desktop --lib session_events`. The [event tests](../../desktop/src/bindings/tests/session_events.rs) check that delayed completions and skipped snapshots cannot bring back an obsolete tray retry.

## Android

1. [MainActivity](../../android/app/src/main/java/io/github/sckrat/openscl4/MainActivity.kt) starts Compose. Select a saved target on the [standard screen](../android-interface.md). [DeviceService](../../android/app/src/main/java/io/github/sckrat/openscl4/features/soundcoredevice/service/DeviceService.kt) owns the lifecycle. Returning to the screen observes the existing session.
2. [`AutoConnectCoordinator`](../../android/app/src/main/java/io/github/sckrat/openscl4/features/autoconnect/AutoConnectCoordinator.kt) owns opening and [recovery](../android-connection-spec.md). The [UniFFI service](../../android/src/modular/service.rs) calls `SessionRunner::start_with_policy` with `ReconnectPolicy::External`. Keep permissions and Bluetooth socket ownership on Android. A failed real open never selects the demo transport.
3. Compose, the foreground notification, widgets and tiles consume the same confirmed state. Bind actions to the displayed target and revision. Discard old callbacks after handover. Regenerate bindings on exported API changes.
4. With the [Android toolchain](../build-android.md), run `./gradlew :app:testX86_64DebugUnitTest --tests '*ModularDeviceServiceTest'` in `android/` (`.\gradlew.bat` on Windows). The [bridge tests](../../android/app/src/test/java/io/github/sckrat/openscl4/features/modular/ModularDeviceServiceTest.kt) open, change, restore and close a virtual A3954 and verify that screen re-entry keeps the same session. Record [device and upgrade checks](../android-interface.md#validation) separately.

## CLI

1. Arguments to `openscl4` and the [headless binary](../../cli/src/main.rs) both reach [`openscl4_cli::main_entry`](../../cli/src/lib.rs). The parser retains each executable's own name in help and errors.
2. For a saved device, [session startup](../../cli/src/session.rs) selects the provider and waits for confirmed state. [Command execution](../../cli/src/session/execute.rs) validates settings against the shared catalog and uses the existing handle. Preserve public setting identifiers and JSON output.
3. Exercise the [scenario command](../../cli/src/cli/scenario.rs) with `openscl4-cli scenario --mock-model A3954`. Its JSON should contain `"model": "A3954"` regardless of spacing. Run `cargo test --locked -p openscl4-cli --test command_name --test device --test scenario_a3954` from the repository root to cover dispatch, saved devices and the virtual scenario.

## Changes shared across clients

Compare the same inputs and observe each client's outcome. For A3949 with one earbud, verify that EQ is unavailable and that a rejected write sends no frame. For A3909, distinguish a confirmed factory preset (`Applied`) from an acknowledged custom curve (`Accepted`). For A3954, switch sound mode and restore it, then interrupt confirmation and check that recovery never replays the write.

Keep model codecs and capabilities with the relevant family. Separate capability changes from refactoring. Preserve [registry order](../../core/crates/models/src/registry.rs) for overlapping formats, compare the public catalog and check the [reference corpus](../../core/data/README.md) and [client matrices](parity.md). For [multipoint operations](../../core/crates/session/tests/dual_with_peers.rs), verify the selected `PeerId`, frame sequence, result and queue progress after a reorder, a duplicate page or a disconnect.

## Historical evidence

The [cleanup and client parity report](../evidence/597-acceptance.md) traces the changes to the shared session, client bindings and CLI. It includes upgrade instructions and the limits of the internal 2.14.0 acceptance checks.

[Client acceptance](https://github.com/SckraT/OpenSCL4/issues/278#issuecomment-8169048203) established the baseline for [driver removal](https://github.com/SckraT/OpenSCL4/pull/543). See the [project archive](../history/archive.md) for previous plans and measurements. For a historical comparison, inspect the [archived implementation](https://github.com/SckraT/OpenSCL4/tree/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src) or the exact revision recorded in the [provenance ledger](../model-parity-provenance.json). Each fixture retains its own source revision. Current code and test references must resolve in the checkout.

The [device catalog](../../lib/src/device_model.rs) retains user-facing names and stored identifiers. [Discovery](../../lib/src/discovery/rules.rs) maps them to [registered drivers](../../core/crates/models/src/registry.rs). [Storage](../../lib/src/storage/) and [profile migration](../../lib/src/storage/profile_migration.rs) preserve upgrade compatibility independently of the retired wire protocol. See [client isolation](../development.md#client-isolation) for the checks.
