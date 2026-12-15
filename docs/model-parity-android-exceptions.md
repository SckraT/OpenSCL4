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
gate rejects a row that cites such an id, and the capabilities whose shared
modular surfaces are not verified are listed as `capabilityGaps` with an Android
ticket instead. An Android exception requires an explicit owner decision for
Android. At A0 the table is empty: no owner decision for Android has been
recorded yet.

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
that no exception uses. At A0 `ownerDecisions` is `{}`.

<!-- android-parity-exceptions:start -->

| ID  | Models | Capabilities | Operations | Call sites | Decision | Reason | Evidence |
| --- | ------ | ------------ | ---------- | ---------- | -------- | ------ | -------- |

<!-- android-parity-exceptions:end -->
