# Accepted Android model-parity exceptions

This file is the only accepted-exception registry of the Android parity
inventory (`scripts/model_parity_android.py`). Every row with
`"status": "exception"` in [`model-parity-android.json`](model-parity-android.json)
names one of the ids below. The gate fails on an undeclared exception, on a
declared exception that no row uses, on a declared model, capability, operation
or call site that no row uses, and on a row outside the exception's declared
scope.

**Desktop/CLI exceptions are not inherited.** The registry in
[`model-parity-exceptions.md`](model-parity-exceptions.md) is the decision of the
dedup surfaces; an id such as `EXC-001` has no meaning for Android. The Android
gate rejects a row that cites such an id. The only Android exception is
`AEXC-001`, backed by the privacy owner decision `OD-001` (#138) and scoped to
the capabilities `serialNumber` and `caseSerialNumber` on read rows. It is a
**capability-level** exception (row field `capabilityExceptions`). All other
capabilities on these rows require their own evidence. The owner rejected
exceptions for the other technical and capture groups on 16 December 2026.
The [final A6 report](https://github.com/SckraT/OpenSCL4/blob/8deca0437a59418d61a0ba61cec79b4a14c41895/docs/evidence/431-android-a6-acceptance.md) records how
issue #431 passed the strict gate with the original privacy scope intact.

The owner decision of [17 December 2026](https://github.com/SckraT/OpenSCL4/issues/431#issuecomment-7800235061)
allows virtual acceptance for the seven dependent models from the inherited
protocol implementations and independently prepared protocol
fixtures, requires explicit state variants and provenance for conditional
availability, and allows acknowledgement-only writes for A3955. That decision
is an **evidence standard, not an exception**: it creates no registry entry,
does not mark any `gap` row or `capabilityGap` as `verified`, and keeps the
16 December 2026 refusal of the five technical exception groups in the
chronology. Privacy decision #138 / `OD-001` and `AEXC-001` remain unchanged:
device and case serial numbers are still not published to `SessionView`, the
catalog, notifications or the widget. Desktop/CLI exception ids remain
unusable in Android rows. The contract for virtual fixtures and the
model → capability → rows → evidence baseline is in
[`model-parity-android.md`](model-parity-android.md) and
[`model-parity-android-baseline.json`](model-parity-android-baseline.json).

## Registry

The table is machine readable: keep the marker comments, the eight columns and
the comma-separated scopes (`all` is allowed for models, capabilities,
operations and call sites). `Evidence` uses the gate reference grammar
(`source:`, `doc:`, `test:`, `run:`, `matrix:`, `fixture:`); semicolons separate
multiple references. `Decision` must name an owner-decision entry `OD-NNN` from
the top-level `ownerDecisions` object of
[`model-parity-android.json`](model-parity-android.json). Each entry has
`owner`, `decidedAt` (`YYYY-MM-DD`), `reference` (a link to the concrete
GitHub issue or pull comment with an `#issuecomment-...` or `#discussion_r...`
anchor) and `summary`. An arbitrary `#NNN` or a plain issue link is not an
owner decision: the gate rejects it, an unknown `OD-NNN`, and an owner decision
that no exception uses. A6 records only `OD-001` (#138 privacy), used by
`AEXC-001` for the two serial capabilities.

<!-- android-parity-exceptions:start -->

| ID       | Models | Capabilities                   | Operations                                                      | Call sites                                 | Decision | Reason                                                                                                                                                                                                                                                                                                                                            | Evidence                                                                                                                                                                                                                                                                                  |
| -------- | ------ | ------------------------------ | --------------------------------------------------------------- | ------------------------------------------ | -------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| AEXC-001 | all    | serialNumber, caseSerialNumber | read-settings, read-settings-notification, read-settings-widget | device-settings-read, notification, widget | OD-001   | Privacy decision #138: device serialNumber (and A3954 caseSerialNumber) may be parsed internally, but must not reach SessionView, the shared catalog, notification or widget. This capability-level exception names only these two capabilities; every other read-row capability is verified or has its own gap, never covered by this exception. | test:android/src/modular/parity_tests.rs::all_forty_models_match_the_reference_snapshot_availability_and_publish_the_surface_fixture; test:android/src/modular/catalog_tests.rs::no_device_identifier_reaches_the_catalog_snapshot; doc:docs/model-parity-android-exceptions.md::AEXC-001 |

<!-- android-parity-exceptions:end --><!-- android-parity-exceptions:end -->
