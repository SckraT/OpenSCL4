# Accepted model-parity exceptions

This file is the only accepted-exception registry of the dedup parity surface gate.
Every cell with `status: exception` in
[`model-parity-surfaces.json`](model-parity-surfaces.json) names one of the ids below;
`scripts/model_parity_surfaces.py --check` fails on an undeclared exception, on a
declared exception that no cell uses, and on a cell outside the exception's declared
scope. The rules for filling the gate are in
[`dedup-parity-gate.md`](dedup-parity-gate.md).

## What belongs here and what does not

- An **accepted exception** is a capability the dedup plan deliberately does not bring
  to parity, with a named decision or an explicit source statement as evidence.
  Privacy decisions, acknowledgement-only operations and pilot-only additions are
  accepted exceptions.
- An **undecided limitation** is not an exception: it stays `unknown` until the parity
  owner accepts it (then it moves here) or closes the gap. The plan's ten undefined
  items are `unknown` on purpose.
- A **known gap** is `missing`, not an exception: the work stays on the parity owner's
  list and the gate stays red until the capability is verified or the gap is accepted
  here with a reason.

## Registry

The table is machine readable: keep the marker comments, the six columns and the
comma-separated scopes (`all` is allowed for models, capabilities and surfaces).
Evidence uses the gate reference grammar (`doc:`, `source:`, `test:`, `run:`,
`fixture:`, `matrix:`); semicolons separate multiple references.

<!-- parity-exceptions:start -->

| ID      | Models                                                                                                                 | Capabilities                   | Surfaces           | Reason                                                                                                                                                                                                                                     | Evidence                                                                                                                                                                                                                               |
| ------- | ---------------------------------------------------------------------------------------------------------------------- | ------------------------------ | ------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| EXC-001 | all                                                                                                                    | setting:serialNumber           | cli, desktop-pilot | Privacy decision #138: the shared catalog and the pilot card never publish a serial number, so the legacy demo's serialNumber entry is not carried over. This is an accepted exception, not parity work.                                   | doc:docs/development.md::Only the model and firmware are published; test:cli/tests/device.rs::virtual_a3954_lists_the_settings_of_the_confirmed_session_state; doc:docs/development.md::no address, serial or Bluetooth name on a card |
| EXC-002 | A3954                                                                                                                  | setting:caseSerialNumber       | cli, desktop-pilot | Privacy decision #138 applies to the charging case serial number as well: the pilot publishes model and firmware, never the case identifier.                                                                                               | doc:docs/development.md::Only the model and firmware are published; test:cli/tests/device.rs::virtual_a3954_lists_the_settings_of_the_confirmed_session_state; doc:docs/development.md::no address, serial or Bluetooth name on a card |
| EXC-003 | A3005, A3035, A3040, A3062, A3330, A3388, A3876, A3936, A3953, A3954, A3955, A3957, A3959, A3968, D1101, D1202, D1202C | setting:dualConnectionsDevices | cli, desktop-pilot | Privacy decision #138: the remembered multipoint sources are addressed by an opaque identity, and the peer list would publish Bluetooth addresses. The legacy raw id list is accepted as not carried over.                                 | doc:docs/development.md::because the peer list publishes Bluetooth addresses; doc:docs/development.md::no address, serial or Bluetooth name on a card                                                                                  |
| EXC-004 | A3955                                                                                                                  | setting:immersiveExperience    | cli, desktop-pilot | A3955 immersiveExperience is acknowledgement-only: the write has a legacy frame but the state has no readable field, so the catalog lists neither a value nor a setting. Accepted as an explicit exception (write refused as unsupported). | doc:docs/development.md::acknowledgement-only with no readable state; test:cli/tests/device.rs::the_parity_matrix_exceptions_are_explicit_unsupported_settings                                                                         |
| EXC-005 | A3954, D1202, D1202C                                                                                                   | setting:windNoiseDetected      | cli, desktop-pilot | windNoiseDetected is read-only information and these states carry no detection bit, so the shared catalog has no value to list. Accepted as a read-only information exception rather than invented data.                                   | doc:docs/development.md::no detection bit                                                                                                                                                                                              |
| EXC-006 | all                                                                                                                    | app:diagnostics-page           | release-desktop    | The diagnostics page is a pilot addition (#320) that dedup must preserve. The release window keeps the legacy diagnostics panel; the exception records that its absence from the legacy window is not a parity gap.                        | doc:docs/development.md::The page and its sidebar entry exist only in the modular window; test:desktop/src/pilot/app_diagnostics.rs::the_prefilled_issue_exists_only_after_a_report                                                    |
| EXC-007 | all                                                                                                                    | app:device-identifier-privacy  | release-desktop    | The pilot deliberately hides MAC addresses and serial numbers on device cards; the legacy release window shows them. The pilot behaviour is kept and the legacy display is not brought back — an accepted exception, not a regression.     | doc:docs/development.md::no address, serial or Bluetooth name on a card                                                                                                                                                                |

<!-- parity-exceptions:end -->

## Revisiting an exception

An exception is a deferred decision, not a place to hide a gap. Remove a row only
together with the cells that use it (the gate names both sides), and record the new
decision in the linked issue or document. Adding a row without using it in the
matrix is a gate error by design.
