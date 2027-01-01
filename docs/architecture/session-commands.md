# Session command routes

The [glossary](../../GLOSSARY.md) names the operation. Input events, queue submission and frame transmission have separate names. Each operation below uses the client's existing [session](../../core/crates/session/src/runner.rs). The pending command supplies its own completion. The view stream publishes confirmed state and may skip intermediate revisions. Read `SessionHandle::latest_view()` for the latest snapshot without creating another subscription.

## Sound mode

- **Android** — The mode control calls `setSoundMode` through the view model, device service and generated bridge. The [native service](../../android/src/modular/service.rs) translates the position and submits `SetSoundMode`. The standard settings screen can also select the catalog row `ambientSoundMode` through `writeSetting`.
- **Desktop** — [Mode tiles](../../desktop/ui/components/modes.slint) send `set-sound-mode`. The window callback and modes binding use `set_sound_mode`. The current list and scale visibility decide whether this tile is available. The tray chooses a stable mode key. Both use `mode_request` in `sound_modes.rs` to translate the key to `SetSoundMode` or `SetAmbientSoundMode`. The position slider retains its `set-scale` event.
- **CLI** — The existing `setting --set ambientSoundMode=Normal` operation follows the setting route. The [catalog](../../lib/src/client/catalog.rs) restores the strength remembered from confirmed state.

On a virtual A3954, issuing the direct Android Normal command at position 6 twice sends two `06 81` frames with body `02 06 00 01`. Each requires a fresh `01 01` reply and returns `Applied`. Repeating a selection alone does not establish `AlreadyInState`.

## Remembered multipoint sources

Android's manual `refreshPeers` queues `submitPeerRefresh`. Automatic polling uses `refreshPeersForLoop` and stays silent. Both call `ModularDeviceService.refreshPeers` with the displayed session token and snapshot revision. The bridge calls `refresh_peers`, which validates the selection and dispatches `RefreshPeers`. An accepted fresh list completes as `Applied`. Read the projected peers from the newer published view. Completion alone can lack the list.

Desktop and CLI expose no corresponding manual refresh. Desktop's paired-device refresh belongs to Bluetooth discovery. Source actions use opaque peer identities that survive list reordering.

## Setting writes

| Client  | Route                                                                                                                                                                                                                                                                                                   |
| ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Android | Compose submits a batch with `submitSettingWrites`. The writer issues one `writeSetting` for each selected row. The [generated binding](../android-interface.md) passes the setting ID and typed JSON to `write_setting`. Tile and widget actions carry the same snapshot constraints.                  |
| Desktop | The [row controls](../../desktop/ui/components/settings.slint) report `set-toggle`, `set-option`, `set-number` or `press`. The window keeps dedicated feature handlers. Generic rows first converge at `write_setting` in `app_settings.rs`, where `RowEdit` carries a toggle, option, number or press. |
| CLI     | [Execution](../../cli/src/session/execute.rs) maps `ExecCommand::Set` to `write_setting`. Parsing and catalog validation precede dispatch. Unavailable settings stop the run. A session failure remains a typed report and the next requested operation may run.                                        |

The catalog translates a device value into a typed session command. The session checks admission, performs any required pre-read and confirms the result. Local profile edits use their store without sending a device frame.

## Which identity to compare

| Value                 | Meaning                                                                                                                                                                                                                            |
| --------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `sessionToken`        | Android's Kotlin token carries `openId`. The selected session owns its native token passed to UniFFI. Compare each token in its own layer. A new open invalidates the old token even if snapshot numbers match.                    |
| `generation`          | Connection attempt within a session. A reconnect can change it without a new open. Desktop dispatches against the shown generation.                                                                                                |
| `snapshotRevision`    | Android's `ModularSessionView.revision`, including service-local updates. The bridge also checks the underlying raw view. Desktop compares `snapshot_revision` on completions against the latest accepted view in that generation. |
| `sound_mode_revision` | The session revision of the last confirmed sound mode or scale position change. Desktop compares it with the completion snapshot so a change and return between deliveries can retire a stale retry.                               |
| `presetRevision`      | Version of the stored record selected under a model and name. A same-name replacement invalidates the selection.                                                                                                                   |
| `commandId`           | The session's `PendingCommand::id()` correlates the submission and completion. A retry gets a new ID. Desktop's banner ID may survive a retry. Android's pending batch ID can cover several commands.                              |

A stale selection is rejected before dispatch. A late result belongs to an earlier submission or target and cannot replace a newer snapshot or remove a newer pending mark. Android surface `sequence` orders the publications used by the coordinator. Widget storage retains the JSON keys `sessionTokenGeneration` and `viewRevision` for `openId` and `snapshotRevision`. Existing intent keys and URI field order remain stable.

## Reading the result

- A readable value needs fresh evidence. `Applied` and `AlreadyInState` both carry confirmed state. The latter sends no modifying frame, as on D1301 when the selected sleep-audio action is already active. The CLI reports both as applied with the observed value.
- A matching acknowledgement alone yields `Accepted` on an ACK-only operation. A3909 custom equalizer gains have this contract. Its factory preset requires state read-back. The CLI prints `accepted (acknowledged)` without echoing the requested gains. Android and Desktop retain the confirmed values.
- Check [Android failure conversion](../../android/src/modular/types.rs) before changing error labels. Core `CommandError::Unconfirmed(cause)` becomes `ConfirmationInterrupted(cause)`. A queue timeout maps to `Unconfirmed`. Kotlin preserves both variants even where they share the unconfirmed message. Desktop distinguishes timeout and other interruption causes. The CLI keeps the underlying command error in its unconfirmed report.
- Compare [native recorder tests](../../android/src/modular/catalog_tests.rs) for A3954 mode writes, A3062 source refresh, A3949 single-earbud refusal and D1301 unchanged state. The generated Kotlin tests in `ModularCatalogTest`, `ModularDeviceServiceTest` and `ModularA3909BatteryTest` exercise the bridge. The A3909 test substitutes a scripted RFCOMM connector and checks both outgoing equalizer payloads. These are virtual checks.
