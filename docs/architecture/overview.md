# OpenSCL4 architecture

Desktop, Android and CLI control devices through the same modular core. Start at the [client entry point](../development.md#device-control) and trace one request through its session to the transport and back. The target, firmware and transport determine what a test can establish.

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

| Responsibility                                                                  | Owner                                                                                                                                   |
| ------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| Provider and split link contracts                                               | [transport](../../core/crates/transport/src/)                                                                                           |
| Frame boundaries, checksums and streaming decode                                | [protocol](../../core/crates/protocol/src/)                                                                                             |
| Registry, capabilities, measured layouts, typed reads and write bodies          | [models](../../core/crates/models/src/)                                                                                                 |
| Command admission, ordering, deadlines, confirmation and reconnect policy       | [session](../../core/crates/session/src/). The Sans-IO machine consumes explicit inputs and time. The runner owns async I/O and timers. |
| Safe probes and diagnostic exports                                              | [diagnostics](../../core/crates/diagnostics/src/) and [ADR-0005](../adr/0005-diagnostics-probes.md)                                     |
| Stored modular profiles and migration                                           | [profiles](../../core/crates/profiles/src/). Keep filesystem work outside the machine.                                                  |
| Platform links and virtual devices                                              | [transports](../../transports/) for Windows, BlueZ and mock. The Android bridge adapts the platform socket.                             |
| Shared availability, sound scales, EQ validation, groupings and preset matching | [client rules](../../lib/src/client/) and [ADR-0001](../adr/0001-compose-slint-shared-behavior.md)                                      |

Keep the portable crates free of OS dependencies and unsafe code. Admit writes only against an identified model and a recognized fresh layout. Preserve safe reads and typed refusals on unknown layouts. A UI control cannot expand the driver's capabilities.

Share the existing session across surfaces. Observe the latest snapshot through `watch` and consume the specific command completion for its outcome. Intermediate snapshots can be skipped. Use the connection generation, target and operation identity to reject stale activity. See the [session command routes](session-commands.md) and [testing standards](../agents/testing-standards.md).

### Identifying D1202 and D1202C

The two models share a serial format and a state layout. Discovery supplies a requested `ConnectTarget`. At each open the session clears the previous hint. After a successful open it reads [`TransportLink::service_uuid`](../../core/crates/transport/src/lib.rs) before splitting the link. A fresh identity or state probe must still confirm the family. A missing, unknown or generic serial-port UUID leaves a matching family response in `Unidentified(AmbiguousModel)`. The session rejects writes as `ReadOnly`.

- [Windows](../../transports/windows/src/lib.rs) returns the UUID from the same RFCOMM service used to open the socket. [BlueZ](../../transports/bluez/src/lib.rs) returns the UUID registered for the profile after connecting and accepting the selected device. Both require a usable service to open a link.
- [Virtual devices](../../transports/mock/src/virtual_device.rs) supply the responder model’s recorded UUID when available. Plain loopback and responders without a discriminator supply `None`.
- [Android RFCOMM](../../android/src/modular/rfcomm.rs) validates the peer address observed on the socket and the UUID selected by the connector. [Android exposes no independent UUID readback](../android-interface.md). A mismatch rejects the open. Contradictory family metadata may still select a socket, but the link withholds the discriminator. Only `AutoConnectCoordinator` initiates recovery.

## Android

Follow the [interface contract](../android-interface.md) from the standard Compose screen to the service and its generated bindings. Record whether the session uses Android RFCOMM or a virtual responder.

- Keep Kotlin, Compose, Room, navigation, permissions and Bluetooth socket ownership on Android. Use [the modular bridge](../../android/src/modular/) for typed session calls. Regenerate bindings on exported API changes.
- `DeviceService` owns the lifecycle for every saved target. Upgrades ignore the former `modularSession` preference. `AutoConnectCoordinator` coordinates openings and recovery with `ReconnectPolicy::External`. A screen re-entry observes the existing session. No second reconnect timer, socket or subscription per screen.
- Project the same session state into Compose, notifications, widgets and tiles. Bind actions to the displayed target and revision. Discard old callbacks after handover. Never substitute a demo device after a real connection fails.
- Separate [virtual parity](https://github.com/SckraT/OpenSCL4/issues/431) from [phone and upgrade acceptance](https://github.com/SckraT/OpenSCL4/issues/276).

## Desktop and CLI

Trace both `openscl4` and its standalone `--desktop-pilot` alias through the same [session bindings](../../desktop/src/pilot/) into the existing [Slint UI](../../desktop/ui/). The tray and the window share one session, even while the window is hidden. Keep native menus, placement and lifecycle platform-specific. Check [Windows tray scope](https://github.com/SckraT/OpenSCL4/issues/438) before changing Linux behavior.

The [CLI](../../cli/src/) also consumes shared settings. Test public commands and virtual pilots independently. Check the other clients when a shared catalog entry, setting type or acceptance rule changes.

## Historical evidence

[Client acceptance](https://github.com/SckraT/OpenSCL4/issues/278#issuecomment-8169048203) established the baseline for [driver removal](https://github.com/SckraT/OpenSCL4/pull/543). For a historical comparison, inspect the [archived implementation](https://github.com/SckraT/OpenSCL4/tree/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/src) or the exact revision recorded in the [provenance ledger](../model-parity-provenance.json). Each fixture retains its own source revision. Current code and test references must resolve in the checkout.

The [device catalog](../../lib/src/device_model.rs) retains user-facing names and stored identifiers. [Discovery](../../lib/src/discovery/rules.rs) maps them to [registered drivers](../../core/crates/models/src/registry.rs). [Storage](../../lib/src/storage/) and [profile migration](../../lib/src/storage/profile_migration.rs) preserve upgrade compatibility independently of the retired wire protocol. See [client isolation](../development.md#client-isolation) for the checks.
