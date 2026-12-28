# OpenSCL4 during migration

Start at the [client entry point](../development.md#device-control-during-the-migration). A single window can serve two backends. Check the actual launch mode, service selection and target on the branch under review. Work towards the modular route without redirecting the shipping client as a side effect.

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

Share the existing session across surfaces. Observe the latest snapshot through `watch` and consume the specific command completion for its outcome. Intermediate snapshots can be skipped. Use the connection generation, target and operation identity to reject stale activity. See [testing standards](../agents/testing-standards.md).

## Android

Follow [#420](https://github.com/SckraT/OpenSCL4/issues/420) and the [interface contract](../android-interface.md). Check which stages exist on the selected branch. A virtual pilot alone cannot establish that the standard screen or real RFCOMM path is wired.

- Keep Kotlin, Compose, Room, navigation, permissions and Bluetooth socket ownership on Android. Use [the modular bridge](../../android/src/modular/) for typed session calls. Regenerate bindings on exported API changes.
- `DeviceService` owns the lifecycle for every saved target. Upgrades ignore the former `modularSession` preference. `AutoConnectCoordinator` coordinates openings and recovery with `ReconnectPolicy::External`. A screen re-entry observes the existing session. No second reconnect timer, socket or subscription per screen.
- Project the same session state into Compose, notifications, widgets and tiles. Bind actions to the displayed target and revision. Discard old callbacks after handover. Never substitute a demo device after a real connection fails.
- Separate [virtual parity](https://github.com/SckraT/OpenSCL4/issues/431) from [phone and upgrade acceptance](https://github.com/SckraT/OpenSCL4/issues/276).

## Desktop and CLI

Trace both `openscl4` and its standalone `--desktop-pilot` alias through the same [session bindings](../../desktop/src/pilot/) into the existing [Slint UI](../../desktop/ui/). A tray action uses its window's backend, even while hidden. Keep native menus, placement and lifecycle platform-specific. Check [Windows tray scope](https://github.com/SckraT/OpenSCL4/issues/438) before changing Linux behavior.

The [CLI](../../cli/src/) also consumes shared settings. Test public commands and virtual pilots independently. Check the other clients when a shared catalog entry, setting type or acceptance rule changes.

## Legacy coexistence

Use [legacy drivers](../../lib/src/devices/) as compatibility references and maintain release behavior when the issue requires it. Preserve migration of stored profiles and shared settings. Verify each remaining consumer before removing a path. [Default activation](https://github.com/SckraT/OpenSCL4/issues/278) precedes [cleanup](https://github.com/SckraT/OpenSCL4/issues/279).
