# Checking client parity

Run these checks from the repository root. Use `python` on Windows if that is the Python 3 executable.

```sh
python3 scripts/model_parity_surfaces.py --report
python3 scripts/model_parity_surfaces.py --check
python3 scripts/model_parity_android.py --check
python3 scripts/model_parity_android.py --check --strict
```

## Desktop and CLI

The [surface checker](../../scripts/model_parity_surfaces.py) compares the [surface matrix](../model-parity-surfaces.json) with the [model inventory](../model-parity-1.2.json). Read the [matrix guide](../model-parity-1.2.md) for per-model evidence and the result vocabulary. A device capability has three cells, one each for `desktop-reference`, `desktop-session` and `cli`. Application features have only the two desktop cells. The reference captures earlier behavior. For a capability change, update the affected rows in both inventories and keep [the original sources](../model-parity-provenance.json) independently traceable.

- Mark a demonstrated result `verified`. On Desktop session and CLI include a `test:` reference to an actual test or a `run:` entry in a recorded check. A source location or prose alone cannot establish the result.
- Mark a demonstrated gap `missing` with its evidence. Use `unknown` without evidence when the result is undecided. Both block `--check`.
- Use `exception` only with evidence and an approved identifier scoped to the model, capability and surface in the [exception registry](../model-parity-exceptions.md). Remove obsolete scopes when behavior changes.

Readiness is the number of verified and accepted exception cells divided by all applicable cells. The report lists gaps. A successful report establishes structural validity, while the check also requires zero blockers. Invalid references and stale exception entries fail both modes.

## Android

The [Android inventory](../model-parity-android.json) has its own [checker](../../scripts/model_parity_android.py) and [exception registry](../model-parity-android-exceptions.md). The [Android guide](../model-parity-android.md) describes the evidence and fixture contracts. Model rows use the model, operation and call site as their key. Application rows use only the operation and call site. Check the actual capabilities and their Android evidence, including service projections and actions. A desktop result cannot verify a widget.

The default check permits tracked gaps with a reason and ticket. Strict mode blocks unresolved rows and capability gaps. Preserve the [reference data](../../core/data/README.md), distinguish mock runs from phone acceptance and retain approved privacy exclusions at their recorded scope. Use [the acceptance archive](../history/archive.md#parity) for past results and the checks above for current coverage.
