"""Tests for the Android model parity inventory (`scripts/model_parity_android.py`).

The inventory has to be complete against the registry's independent
`demoSettings` list, and the gate has to catch the failure modes named in #421:
a removed model, a lost capability, a duplicate key, missing or unresolvable
evidence, and an exception that is not declared, stale or outside its scope.
The A0 command accepts tracked gaps; the A6 strict command blocks them.
"""

import copy
import importlib.util
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts/model_parity_android.py"
CONTRACT_SCRIPT = ROOT / "scripts/model_parity_android_contract.py"
DATA_PATH = ROOT / "docs/model-parity-android.json"
REGISTRY_PATH = ROOT / "docs/model-parity-1.2.json"
SHARED_PATH = ROOT / "docs/model-parity-surfaces.json"
BASELINE_PATH = ROOT / "docs/model-parity-android-baseline.json"
FIXTURES_PATH = ROOT / "docs/model-parity-android-fixtures.json"

SPEC = importlib.util.spec_from_file_location("model_parity_android", SCRIPT)
android = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = android
SPEC.loader.exec_module(android)


def load_gate():
    return android.AndroidGate(ROOT)


def _model(document, code):
    return next(model for model in document["models"] if model["code"] == code)


def _row(model, operation, call_site):
    return next(
        row
        for row in model["rows"]
        if row["operation"] == operation and row["callSite"] == call_site
    )


def _registry_codes():
    registry = json.loads(REGISTRY_PATH.read_text(encoding="utf-8"))
    return [model["code"] for model in registry["models"]]


def _registry_capabilities(code):
    registry = json.loads(REGISTRY_PATH.read_text(encoding="utf-8"))
    model = next(model for model in registry["models"] if model["code"] == code)
    return {
        capability
        for ids in model["demoSettings"].values()
        for capability in ids
    }


def load_baseline():
    return json.loads(BASELINE_PATH.read_text(encoding="utf-8"))


def load_contract():
    spec = importlib.util.spec_from_file_location(
        "model_parity_android_contract", CONTRACT_SCRIPT
    )
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


def make_copy_root(directory, mutate=None):
    root = Path(directory)
    for name in ("lib", "android", "core"):
        target = root / name
        try:
            os.symlink(ROOT / name, target, target_is_directory=True)
        except OSError:
            subprocess.run(
                ["cmd", "/c", "mklink", "/J", str(target), str(ROOT / name)],
                capture_output=True,
                text=True,
                check=True,
            )
    docs = root / "docs"
    docs.mkdir()
    for name in (
        "model-parity-android.json",
        "model-parity-1.2.json",
        "model-parity-surfaces.json",
        "model-parity-android-exceptions.md",
        "model-parity-android.md",
        "model-parity-android-fixtures.json",
    ):
        shutil.copyfile(ROOT / "docs" / name, docs / name)
    if mutate is not None:
        data_path = docs / "model-parity-android.json"
        data = json.loads(data_path.read_text(encoding="utf-8"))
        mutate(data)
        data_path.write_text(json.dumps(data), encoding="utf-8")
    return root


def reopen_a3028_gaps(data):
    model = next(m for m in data["models"] if m["code"] == "A3028")
    for row in model["rows"]:
        if row["operation"] in ("read-settings", "write-settings"):
            row["status"] = "gap"
            row.pop("evidence", None)
            row["gap"] = {"ticket": "#431", "reason": "synthetic gap for handoff test"}
    entry = next(e for e in model["capabilityGaps"] if e["capability"] == "autoPowerOff")
    entry["status"] = "gap"
    entry.pop("evidence", None)


EXPECTED_BASE_SHA = "a99bef6b27600aa73ad2cc84cb3f943760656cf9"
EXPECTED_MATRIX_REVISION = "6ffbed9c3f25a13d8ee49e5377dcf43092dd2192"
MISSING = object()

SEVEN_MODEL_BLOCKERS = {
    "A3028": (4, 1),
    "A3029": (4, 1),
    "A3909": (3, 1),
    "A3931": (4, 6),
    "A3935": (4, 6),
    "A3951": (4, 3),
    "A3955": (4, 1),
}


def baseline_errors(baseline, gate):
    """Validate the committed historical baseline map against fixed facts."""
    errors = []
    if not isinstance(baseline, dict):
        return ["baseline snapshot must be a JSON object"]
    if baseline.get("schemaVersion") != 1:
        errors.append("baseline schemaVersion must be 1")
    if baseline.get("contractIssue") != "#465":
        errors.append("baseline contractIssue must be #465")
    for field, expected in (
        ("baseSha", EXPECTED_BASE_SHA),
        ("matrixRevision", EXPECTED_MATRIX_REVISION),
    ):
        value = baseline.get(field)
        if not isinstance(value, str) or not re.fullmatch(r"[0-9a-f]{40}", value):
            errors.append(f"baseline {field} must be a 40-char commit SHA")
        elif value != expected:
            errors.append(f"baseline {field} must be {expected}, got {value!r}")
    expected_counts = {
        "models": 40,
        "modelRows": 160,
        "applicationRows": 34,
        "rows": 194,
        "capabilities": 1131,
        "byStatus": {"verified": 167, "gap": 27, "exception": 0, "unknown": 0},
        "capabilityGaps": {"total": 82, "resolved": 63, "gap": 19},
        "capabilityExceptionRecords": 123,
        "capabilityExceptionsUsed": {"AEXC-001": 123},
        "rowExceptionsUsed": {},
        "ownerDecisions": ["OD-001"],
        "blockingA0": 0,
        "blockingA6": 46,
    }
    if baseline.get("counts") != expected_counts:
        errors.append(
            f"baseline counts must be {expected_counts}, got {baseline.get('counts')!r}"
        )
    models = baseline.get("models")
    application = baseline.get("application")
    if not isinstance(models, dict) or len(models) != 40:
        errors.append("baseline models must be an object with 40 codes")
        return errors
    registry = json.loads(REGISTRY_PATH.read_text(encoding="utf-8"))
    registry_by_code = {model["code"]: model for model in registry["models"]}
    if set(models) != set(registry_by_code):
        errors.append("baseline model codes differ from the registry")
    status_counts = {"verified": 0, "gap": 0, "exception": 0, "unknown": 0}
    capability_exception_records = 0
    capability_exception_used = {}
    gap_rows_by_model = {}
    open_caps_by_model = {}
    total_capability_gaps = 0
    resolved_capability_gaps = 0
    for code, model in models.items():
        registry_model = registry_by_code.get(code)
        if registry_model is None:
            continue
        if not isinstance(model, dict):
            errors.append(f"{code}: baseline model must be an object")
            continue
        if model.get("legacyDriver") != registry_model.get("legacyDriver"):
            errors.append(f"{code}: baseline legacyDriver diverges from the registry")
        expected_caps = {
            capability
            for ids in registry_model["demoSettings"].values()
            for capability in ids
        }
        capabilities = model.get("capabilities")
        if not isinstance(capabilities, dict):
            errors.append(f"{code}: baseline capability map must be an object")
            capabilities = {}
        elif set(capabilities) != expected_caps:
            errors.append(f"{code}: baseline capability map differs from the registry")
        rows = model.get("rows")
        if not isinstance(rows, dict):
            errors.append(f"{code}: baseline rows must be an object")
            continue
        expected_keys = {
            f"{operation}/{call_site}"
            for operation, call_site in android.MODEL_OPERATION_CALLSITES.items()
        }
        if set(rows) != expected_keys:
            errors.append(f"{code}: baseline row keys differ from the four operations")
        for row_key, row in rows.items():
            if not isinstance(row, dict):
                errors.append(f"{code}/{row_key}: baseline row must be an object")
                continue
            operation, _, call_site = row_key.partition("/")
            status = row.get("status")
            if row.get("operation") != operation or row.get("callSite") != call_site:
                errors.append(f"{code}/{row_key}: baseline row key fields disagree")
            if not isinstance(status, str) or status not in status_counts:
                errors.append(f"{code}/{row_key}: invalid baseline status {status!r}")
                continue
            status_counts[status] += 1
            evidence = row.get("evidence", [])
            if not isinstance(evidence, list) or not all(
                isinstance(item, str) for item in evidence
            ):
                errors.append(f"{code}/{row_key}: baseline evidence must be a list of strings")
                evidence = []
            if status == "verified":
                if not evidence or not any(
                    item.startswith(("test:", "run:")) for item in evidence
                ):
                    errors.append(
                        f"{code}/{row_key}: verified baseline row lacks test/run evidence"
                    )
                for reference in evidence:
                    error = gate._resolve_reference(reference)
                    if error:
                        errors.append(f"{code}/{row_key}: baseline evidence {error}")
            elif status == "gap":
                gap = row.get("gap")
                if not isinstance(gap, dict) or gap.get("ticket") != "#431" or not (
                    isinstance(gap.get("reason"), str) and gap["reason"].strip()
                ):
                    errors.append(
                        f"{code}/{row_key}: gap baseline row needs #431 and a reason"
                    )
                if evidence:
                    errors.append(
                        f"{code}/{row_key}: gap baseline row must not claim evidence"
                    )
                gap_rows_by_model[code] = gap_rows_by_model.get(code, 0) + 1
            expected_exceptions = {}
            if operation != "write-settings":
                expected_exceptions["serialNumber"] = "AEXC-001"
                if code == "A3954":
                    expected_exceptions["caseSerialNumber"] = "AEXC-001"
            actual_exceptions = row.get("capabilityExceptions", {})
            if actual_exceptions != expected_exceptions:
                errors.append(
                    f"{code}/{row_key}: baseline capabilityExceptions must be "
                    f"{expected_exceptions}, got {actual_exceptions!r}"
                )
            if not isinstance(actual_exceptions, dict):
                actual_exceptions = {}
            for exception_id in actual_exceptions.values():
                if not isinstance(exception_id, str):
                    errors.append(
                        f"{code}/{row_key}: baseline capabilityException id must be a string"
                    )
                    continue
                capability_exception_records += 1
                capability_exception_used[exception_id] = (
                    capability_exception_used.get(exception_id, 0) + 1
                )
            if status == "exception":
                errors.append(f"{code}/{row_key}: baseline has no row-level exception")
            if status == "unknown":
                errors.append(f"{code}/{row_key}: baseline has no unknown row")
        for capability in expected_caps:
            group = next(
                group
                for group, ids in registry_model["demoSettings"].items()
                if capability in ids
            )
            expected_row_keys = {
                f"{operation}/{call_site}"
                for operation, call_site in android.MODEL_OPERATION_CALLSITES.items()
                if operation != "write-settings" or group in ("controls", "actions")
            }
            capability_rows = capabilities.get(capability)
            if (
                not isinstance(capability_rows, list)
                or not all(isinstance(item, str) for item in capability_rows)
                or set(capability_rows) != expected_row_keys
            ):
                errors.append(
                    f"{code}/{capability}: baseline capability row map must be "
                    f"{sorted(expected_row_keys)}"
                )
        capability_gaps = model.get("capabilityGaps")
        if not isinstance(capability_gaps, dict):
            errors.append(f"{code}: baseline capabilityGaps must be an object")
            continue
        for capability, entry in capability_gaps.items():
            total_capability_gaps += 1
            if capability not in expected_caps:
                errors.append(
                    f"{code}/{capability}: baseline capability gap is not in the registry"
                )
            if not isinstance(entry, dict):
                errors.append(
                    f"{code}/{capability}: baseline capabilityGap must be an object"
                )
                continue
            status = entry.get("status")
            evidence = entry.get("evidence", [])
            if not isinstance(evidence, list) or not all(
                isinstance(item, str) for item in evidence
            ):
                errors.append(
                    f"{code}/{capability}: baseline gap evidence must be a list of strings"
                )
                evidence = []
            if status == "resolved":
                resolved_capability_gaps += 1
                if not evidence or not any(
                    item.startswith(("test:", "run:")) for item in evidence
                ):
                    errors.append(
                        f"{code}/{capability}: resolved baseline gap lacks test/run evidence"
                    )
                for reference in evidence:
                    error = gate._resolve_reference(reference)
                    if error:
                        errors.append(f"{code}/{capability}: baseline gap evidence {error}")
            elif status == "gap":
                if evidence:
                    errors.append(
                        f"{code}/{capability}: open baseline gap must not claim evidence"
                    )
                open_caps_by_model[code] = open_caps_by_model.get(code, 0) + 1
            else:
                errors.append(
                    f"{code}/{capability}: invalid baseline gap status {status!r}"
                )
            if entry.get("ticket") != "#431":
                errors.append(f"{code}/{capability}: baseline gap ticket must be #431")
    if isinstance(application, dict):
        status_counts["verified"] += len(application)
    if status_counts != expected_counts["byStatus"]:
        errors.append(
            f"baseline status counts {status_counts} != {expected_counts['byStatus']}"
        )
    if capability_exception_records != 123 or capability_exception_used != {"AEXC-001": 123}:
        errors.append(
            f"baseline capability exceptions {capability_exception_records} "
            f"{capability_exception_used} != 123 AEXC-001"
        )
    if total_capability_gaps != 82 or resolved_capability_gaps != 63:
        errors.append(
            f"baseline capability gaps {total_capability_gaps} / {resolved_capability_gaps} "
            "!= 82 / 63"
        )
    expected_gap_rows = {code: rows for code, (rows, _caps) in SEVEN_MODEL_BLOCKERS.items()}
    if gap_rows_by_model != expected_gap_rows:
        errors.append(
            f"baseline gap rows by model {gap_rows_by_model} != {expected_gap_rows}"
        )
    expected_open_caps = {
        code: caps for code, (_rows, caps) in SEVEN_MODEL_BLOCKERS.items()
    }
    if open_caps_by_model != expected_open_caps:
        errors.append(
            f"baseline open capabilityGaps by model {open_caps_by_model} != {expected_open_caps}"
        )
    if sum(gap_rows_by_model.values()) != 27 or sum(open_caps_by_model.values()) != 19:
        errors.append(
            f"baseline seven-model totals {sum(gap_rows_by_model.values())} rows / "
            f"{sum(open_caps_by_model.values())} open gaps != 27 / 19"
        )
    if not isinstance(application, dict) or len(application) != 34:
        errors.append("baseline application map must contain 34 rows")
    else:
        expected_app_keys = {
            f"{operation}/{call_site}" for operation, call_site in android.APPLICATION_ROWS
        }
        if set(application) != expected_app_keys:
            errors.append("baseline application keys differ from APPLICATION_ROWS")
        for key, row in application.items():
            if not isinstance(row, dict):
                errors.append(f"baseline application/{key}: row must be an object")
                continue
            operation, _, call_site = key.partition("/")
            status = row.get("status")
            if (
                row.get("operation") != operation
                or row.get("callSite") != call_site
                or status != "verified"
            ):
                errors.append(f"baseline application/{key}: malformed baseline row")
            evidence = row.get("evidence", [])
            if not isinstance(evidence, list) or not all(
                isinstance(item, str) for item in evidence
            ):
                errors.append(
                    f"baseline application/{key}: evidence must be a list of strings"
                )
                evidence = []
            if not evidence or not any(
                item.startswith(("test:", "run:")) for item in evidence
            ):
                errors.append(
                    f"baseline application/{key}: missing test/run evidence"
                )
            for reference in evidence:
                error = gate._resolve_reference(reference)
                if error:
                    errors.append(f"baseline application/{key}: {error}")
    return errors


def progress_errors(gate, baseline):
    """Check the live matrix progresses from the baseline without hiding gaps."""
    errors = list(gate.validate())
    report = gate.report()
    counts = baseline.get("counts", {})
    expected_static = {
        "models": 40,
        "modelRows": 160,
        "applicationRows": 34,
        "rows": 194,
        "capabilities": 1131,
        "coveredCapabilities": 1131,
        "capabilityGaps": 82,
        "blockingA0": 0,
    }
    for field, expected in expected_static.items():
        if report.get(field) != expected:
            errors.append(f"current report {field}={report.get(field)!r} != {expected}")
    by_status = report.get("byStatus", {})
    if by_status.get("unknown", 0) != 0:
        errors.append("current matrix has unknown rows")
    if by_status.get("exception", 0) != 0:
        errors.append("current matrix has row-level exceptions")
    base_status = counts.get("byStatus", {})
    if by_status.get("verified", 0) < base_status.get("verified", 0):
        errors.append("verified rows regressed below the baseline")
    if by_status.get("gap", 0) > base_status.get("gap", 0):
        errors.append("gap rows increased above the baseline")
    if report.get("openCapabilityGaps", 0) > counts.get("capabilityGaps", {}).get("gap", 0):
        errors.append("open capabilityGaps increased above the baseline")
    if report.get("resolvedCapabilityGaps", 0) < counts.get("capabilityGaps", {}).get(
        "resolved", 0
    ):
        errors.append("resolved capabilityGaps regressed below the baseline")
    if report.get("capabilityExceptions") != 123:
        errors.append("privacy capability-exception records changed from 123")
    if report.get("capabilityExceptionsUsed") != {"AEXC-001": 123}:
        errors.append("privacy capability-exception AEXC-001 scope changed")
    if report.get("exceptionsUsed") != {}:
        errors.append("unexpected row-level exception introduced")
    if set(gate.data.get("ownerDecisions", {})) != {"OD-001"}:
        errors.append("ownerDecisions must remain OD-001 only")
    if {entry.get("id") for entry in gate.exceptions} != {"AEXC-001"}:
        errors.append("exceptions registry must remain AEXC-001 only")
    blocking = report.get("blockingA6", 0)
    if blocking != by_status.get("gap", 0) + report.get("openCapabilityGaps", 0):
        errors.append(
            "blockingA6 must equal current row gaps plus open capabilityGaps"
        )
    if blocking == 0 and by_status.get("verified") != 194:
        errors.append("zero blockingA6 requires 194 verified rows")
    if report.get("rows") != sum(by_status.values()):
        errors.append("report row total does not equal status total")
    baseline_models = baseline.get("models", {})
    current_models = {
        model.get("code"): model for model in gate.data.get("models", [])
    }
    if set(current_models) != set(baseline_models):
        errors.append("current model set differs from the baseline")
    for code, base_model in baseline_models.items():
        current_model = current_models.get(code)
        if current_model is None:
            continue
        base_rows = base_model.get("rows", {})
        current_rows = {
            f"{row.get('operation')}/{row.get('callSite')}": row
            for row in current_model.get("rows", [])
        }
        if set(current_rows) != set(base_rows):
            errors.append(f"{code}: row set changed from the baseline")
        for row_key, base_row in base_rows.items():
            current_row = current_rows.get(row_key)
            if current_row is None:
                continue
            base_state = base_row.get("status")
            current_state = current_row.get("status")
            if base_state == "verified" and current_state != "verified":
                errors.append(
                    f"{code}/{row_key}: verified baseline row regressed to {current_state!r}"
                )
            if base_state == "gap":
                if current_state == "gap":
                    gap = current_row.get("gap") or {}
                    if gap.get("ticket") != "#431" or not str(gap.get("reason", "")).strip():
                        errors.append(f"{code}/{row_key}: open gap lost its #431 ticket/reason")
                elif current_state == "verified":
                    evidence = current_row.get("evidence", [])
                    if not any(
                        isinstance(item, str) and item.startswith(("test:", "run:"))
                        for item in evidence
                    ):
                        errors.append(
                            f"{code}/{row_key}: closed gap has no test/run evidence"
                        )
                else:
                    errors.append(
                        f"{code}/{row_key}: baseline gap became invalid status {current_state!r}"
                    )
            if current_row.get("capabilityExceptions", {}) != base_row.get(
                "capabilityExceptions", {}
            ):
                errors.append(
                    f"{code}/{row_key}: capabilityExceptions changed from the baseline"
                )
        base_caps = base_model.get("capabilityGaps", {})
        current_caps = {
            entry.get("capability"): entry
            for entry in current_model.get("capabilityGaps", [])
        }
        if set(current_caps) != set(base_caps):
            errors.append(f"{code}: capabilityGaps set changed from the baseline")
        for capability, base_entry in base_caps.items():
            current_entry = current_caps.get(capability)
            if current_entry is None:
                continue
            base_state = base_entry.get("status")
            current_state = current_entry.get("status")
            evidence = current_entry.get("evidence", [])
            if base_state == "resolved" and current_state != "resolved":
                errors.append(
                    f"{code}/{capability}: resolved capabilityGap regressed to {current_state!r}"
                )
            if base_state == "gap":
                if current_state not in ("gap", "resolved"):
                    errors.append(
                        f"{code}/{capability}: capabilityGap has invalid status {current_state!r}"
                    )
                elif current_state == "resolved" and not any(
                    isinstance(item, str) and item.startswith(("test:", "run:"))
                    for item in evidence
                ):
                    errors.append(
                        f"{code}/{capability}: resolved gap lacks test/run evidence"
                    )
                elif current_state == "gap" and evidence:
                    errors.append(
                        f"{code}/{capability}: open gap must not claim evidence"
                    )
            if current_state == "resolved" and not any(
                isinstance(item, str) and item.startswith(("test:", "run:"))
                for item in evidence
            ):
                errors.append(f"{code}/{capability}: resolved gap lacks test/run evidence")
            if current_state == "gap" and evidence:
                errors.append(f"{code}/{capability}: open gap must not claim evidence")
        if len(current_rows) != 4:
            errors.append(f"{code}: current model rows count changed from four")
    base_app = baseline.get("application", {})
    current_app = {
        f"{row.get('operation')}/{row.get('callSite')}": row
        for row in gate.data.get("application", [])
    }
    if set(current_app) != set(base_app):
        errors.append("application row set differs from the baseline")
    for key, row in current_app.items():
        if row.get("status") != "verified":
            errors.append(f"application/{key}: status changed from verified")
    return errors


def valid_exception_for(gate, code="A3004", operation="write-settings"):
    """Add a test-only owner-approved exception for one verified row.

    The real A6 document already carries its reviewed exceptions, so a synthetic
    test exception has its own id/decision and must not replace them.
    """
    model = _model(gate.data, code)
    row = next(
        row
        for row in model["rows"]
        if row["operation"] == operation and row["status"] == "verified"
    )
    row.pop("gap", None)
    row["status"] = "exception"
    row["exception"] = "AEXC-099"
    row["evidence"] = ["source:lib/src/api/settings.rs::is_writable"]
    gate.data.setdefault("ownerDecisions", {})["OD-099"] = {
        "owner": "SckraT",
        "decidedAt": "2026-12-15",
        "reference": "https://github.com/SckraT/OpenSCL4/issues/421#issuecomment-123456",
        "summary": "Test-only owner decision.",
    }
    gate.exceptions.insert(
        0,
        {
            "id": "AEXC-099",
            "models": code,
            "capabilities": "all",
            "operations": operation,
            "call_sites": row["callSite"],
            "decision": "OD-099",
            "reason": "A test-only exception.",
            "evidence": "source:lib/src/api/settings.rs::is_writable",
        },
    )
    return row

class ValidDocumentTest(unittest.TestCase):
    def setUp(self):
        self.gate = load_gate()

    def test_document_is_structurally_valid(self):
        self.assertEqual([], self.gate.validate())

    def test_models_are_the_forty_registry_codes(self):
        registry_codes = _registry_codes()
        gate_codes = [model["code"] for model in self.gate.data["models"]]
        self.assertEqual(40, len(gate_codes))
        self.assertEqual(registry_codes, gate_codes)

    def test_every_registry_capability_is_covered_exactly(self):
        covered_total = 0
        for model in self.gate.data["models"]:
            expected = _registry_capabilities(model["code"])
            covered = {
                capability
                for row in model["rows"]
                for capability in row["capabilities"]
            }
            with self.subTest(model=model["code"]):
                self.assertEqual(expected, covered)
            covered_total += len(covered)
        self.assertEqual(1131, covered_total)

    def test_row_keys_are_unique_per_model_and_application(self):
        for model in self.gate.data["models"]:
            keys = [(row["operation"], row["callSite"]) for row in model["rows"]]
            self.assertEqual(len(keys), len(set(keys)), model["code"])
        app_keys = [
            (row["operation"], row["callSite"]) for row in self.gate.data["application"]
        ]
        self.assertEqual(len(app_keys), len(set(app_keys)))

    def test_every_row_names_its_legacy_source_and_legacy_sha(self):
        revision = self.gate.data["sourceRevision"]
        self.assertRegex(revision, r"^[0-9a-f]{40}$")
        for model in self.gate.data["models"]:
            for row in model["rows"]:
                with self.subTest(model=model["code"], row=row["operation"]):
                    self.assertEqual(revision, row["legacySha"])
                    self.assertTrue(row["legacy"])
                    self.assertIn("matrix:", " ".join(row["legacy"]))
                    for field in ("availability", "values", "newPath"):
                        self.assertTrue(row[field].strip(), field)
        for row in self.gate.data["application"]:
            self.assertEqual(revision, row["legacySha"])
            self.assertTrue(row["legacy"])

    def test_every_gap_has_a_declared_ticket_and_a_reason(self):
        for model in self.gate.data["models"]:
            for row in model["rows"]:
                if row["status"] != "gap":
                    continue
                with self.subTest(model=model["code"], row=row["operation"]):
                    self.assertIn(row["gap"]["ticket"], self.gate.data["tickets"])
                    self.assertTrue(row["gap"]["reason"].strip())
        for row in self.gate.data["application"]:
            if row["status"] == "gap":
                self.assertIn(row["gap"]["ticket"], self.gate.data["tickets"])
                self.assertTrue(row["gap"]["reason"].strip())

    def test_every_verified_row_has_resolving_test_evidence(self):
        for model in self.gate.data["models"]:
            for row in model["rows"]:
                if row["status"] != "verified":
                    continue
                with self.subTest(model=model["code"], row=row["operation"]):
                    self.assertTrue(
                        any(
                            reference.startswith(("test:", "run:"))
                            for reference in row["evidence"]
                        )
                    )

    def test_android_exceptions_are_not_desktop_or_cli_ids(self):
        self.assertTrue(self.gate.exceptions)
        for exception in self.gate.exceptions:
            with self.subTest(exception=exception["id"]):
                self.assertRegex(exception["id"], r"^AEXC-\d{3}$")
                self.assertRegex(exception["decision"], r"^OD-\d{3}$")
                self.assertIn(exception["decision"], self.gate.data["ownerDecisions"])
        for model in self.gate.data["models"]:
            for row in model["rows"]:
                if row["status"] == "exception":
                    self.assertRegex(row["exception"], r"^AEXC-\d{3}$")
                    self.assertNotRegex(row["exception"], r"^EXC-")
                else:
                    self.assertNotIn("exception", row)
        for decision in self.gate.data["ownerDecisions"].values():
            self.assertRegex(decision["reference"], r"#issuecomment-\d+$")
        self.assertIn("AEXC-001", {e["id"] for e in self.gate.exceptions})

    def test_capability_gaps_match_the_shared_surface_matrix(self):
        expected = self.gate._expected_shared_gaps()
        total = 0
        for model in self.gate.data["models"]:
            actual = {
                entry["capability"]: set(entry.get("sharedExceptions", []))
                for entry in model["capabilityGaps"]
            }
            with self.subTest(model=model["code"]):
                self.assertEqual(expected.get(model["code"], {}), actual)
            total += len(actual)
        self.assertEqual(82, total)

    def test_application_inventory_is_fixed(self):
        keys = [
            (row["operation"], row["callSite"]) for row in self.gate.data["application"]
        ]
        self.assertEqual(set(android.APPLICATION_ROWS), set(keys))
        self.assertEqual(len(android.APPLICATION_ROWS), len(keys))

    def test_required_model_operations_and_exact_membership(self):
        registry = json.loads(REGISTRY_PATH.read_text(encoding="utf-8"))
        by_code = {model["code"]: model for model in registry["models"]}
        for model in self.gate.data["models"]:
            registry_model = by_code[model["code"]]
            with self.subTest(model=model["code"]):
                operations = [row["operation"] for row in model["rows"]]
                self.assertEqual(sorted(android.MODEL_OPERATIONS), sorted(operations))
                all_caps = {
                    capability
                    for ids in registry_model["demoSettings"].values()
                    for capability in ids
                }
                writable = {
                    capability
                    for group in ("controls", "actions")
                    for capability in registry_model["demoSettings"].get(group, [])
                }
                for row in model["rows"]:
                    capabilities = set(row["capabilities"])
                    if row["operation"] == "write-settings":
                        self.assertEqual(writable, capabilities, row["operation"])
                    else:
                        self.assertEqual(all_caps, capabilities, row["operation"])
                    self.assertEqual(
                        android.MODEL_OPERATION_CALLSITES[row["operation"]],
                        row["callSite"],
                    )

    def test_model_rows_are_model_specific(self):
        for operation in android.MODEL_OPERATIONS:
            for field in ("values", "availability", "newPath"):
                texts = [
                    next(row for row in model["rows"] if row["operation"] == operation)[field]
                    for model in self.gate.data["models"]
                ]
                with self.subTest(operation=operation, field=field):
                    self.assertGreaterEqual(
                        len(set(texts)), 25, "texts look templated across models"
                    )
        a3954_text = " ".join(
            " ".join(str(row[field]) for field in ("values", "availability", "newPath"))
            for row in _model(self.gate.data, "A3954")["rows"]
        )
        self.assertNotIn("HueColorPicker", a3954_text)
        self.assertNotIn("TimeOfDay", a3954_text)
        a3876_read = _row(
            _model(self.gate.data, "A3876"), "read-settings", "device-settings-read"
        )
        self.assertIn("HueColorPicker (1): lightsColor", a3876_read["values"])
        d1301_text = " ".join(
            " ".join(str(row[field]) for field in ("values", "availability", "newPath"))
            for row in _model(self.gate.data, "D1301")["rows"]
        )
        self.assertNotIn("Equalizer", d1301_text)
        self.assertNotIn("PresetEqualizerProfileSelect", d1301_text)
        self.assertIn("autoStopTimerDuration [1..240, шаг 1]", d1301_text)
        self.assertIn("createAlarm", d1301_text)
        a3949_write = _row(
            _model(self.gate.data, "A3949"), "write-settings", "device-settings-write"
        )
        self.assertNotIn("customEqualizerProfile", a3949_write["values"])
        self.assertIn("gamingMode", a3949_write["values"])
        a3954_widget = _row(
            _model(self.gate.data, "A3954"), "read-settings-widget", "widget"
        )
        self.assertIn("только читает", a3954_widget["values"])
        self.assertIn("Equalizer (1): volumeAdjustments", a3954_widget["values"])
        self.assertIn("Disabled: limitHighVolumeDbLimit", a3954_widget["availability"])

    def test_storage_inventory_covers_legacy_stores(self):
        rows = {
            (row["operation"], row["callSite"]): row
            for row in self.gate.data["application"]
        }
        for key in (
            ("storage.equalizer-profiles", "legacy-storage"),
            ("storage.whats-new", "whats-new-store"),
            ("storage.profile-backup", "legacy-profile-migration"),
        ):
            self.assertIn(key, rows)
        preferences = rows[("storage.preferences", "preferences")]
        preference_text = preferences["availability"] + " " + preferences["values"]
        for key in (
            "autoConnect",
            "theme",
            "dynamicColor",
            "earbudsColor",
            "lastDeviceMacAddress",
            "soundModesView",
            "showOneEarbudBadge",
            "systemBatteryMode",
            "overviewLayout",
            "quickToggles",
        ):
            self.assertIn(key, preference_text)
        whats_new = rows[("storage.whats-new", "whats-new-store")]
        whats_new_text = whats_new["availability"] + " " + whats_new["values"]
        self.assertIn("whats-new", whats_new_text)
        self.assertIn("version2BreakingChangesMessageShown", whats_new_text)
        equalizer = rows[("storage.equalizer-profiles", "legacy-storage")]
        self.assertIn("equalizer_profile", equalizer["values"])
        self.assertIn("custom_equalizer_profile", equalizer["values"])
        backup = rows[("storage.profile-backup", "legacy-profile-migration")]
        self.assertIn("legacy-profiles.sqlite", backup["availability"])

    def test_special_models_have_explicit_notes_and_gaps(self):
        for code in ("A3954", "A3062", "A3949", "D1202", "D1202C"):
            with self.subTest(model=code):
                model = _model(self.gate.data, code)
                self.assertTrue(model["notes"])
        a3954 = _model(self.gate.data, "A3954")
        self.assertEqual(
            {"caseSerialNumber", "dualConnectionsDevices", "serialNumber"},
            {entry["capability"] for entry in a3954["capabilityGaps"]},
        )
        d1202 = _model(self.gate.data, "D1202")
        d1202c = _model(self.gate.data, "D1202C")
        self.assertEqual(d1202["legacyDriver"], d1202c["legacyDriver"])
        self.assertEqual(
            {row["operation"] for row in d1202["rows"]},
            {row["operation"] for row in d1202c["rows"]},
        )

    def test_operations_cover_model_and_application_vocabulary(self):
        declared = {
            operation["id"]: operation["kind"]
            for operation in self.gate.data["operations"]
        }
        self.assertEqual(
            {**android.MODEL_OPERATIONS, **android.APPLICATION_OPERATIONS},
            declared,
        )

    def test_every_call_site_resolves(self):
        for call_site in self.gate.data["callSites"]:
            with self.subTest(call_site=call_site["id"]):
                self.assertIsNone(
                    self.gate._resolve_baseline_reference(call_site["ref"]),
                    call_site["ref"],
                )

    def test_report_totals_are_consistent(self):
        baseline = load_baseline()
        report = self.gate.report()
        self.assertEqual(40, report["models"])
        self.assertEqual(160, report["modelRows"])
        self.assertEqual(34, report["applicationRows"])
        self.assertEqual(194, report["rows"])
        self.assertEqual(1131, report["capabilities"])
        self.assertEqual(1131, report["coveredCapabilities"])
        self.assertEqual(82, report["capabilityGaps"])
        self.assertEqual(report["rows"], sum(report["byStatus"].values()))
        self.assertEqual(0, report["blockingA0"])
        self.assertEqual(
            report["blockingA6"],
            report["byStatus"]["gap"] + report["openCapabilityGaps"],
        )
        self.assertEqual(
            len(report["gaps"]),
            report["byStatus"]["gap"] + report["byStatus"]["unknown"],
        )
        self.assertGreaterEqual(
            report["byStatus"]["verified"],
            baseline["counts"]["byStatus"]["verified"],
        )
        self.assertLessEqual(
            report["byStatus"]["gap"], baseline["counts"]["byStatus"]["gap"]
        )
        self.assertLessEqual(
            report["openCapabilityGaps"],
            baseline["counts"]["capabilityGaps"]["gap"],
        )
        self.assertGreaterEqual(
            report["resolvedCapabilityGaps"],
            baseline["counts"]["capabilityGaps"]["resolved"],
        )
        self.assertEqual(0, report["byStatus"]["exception"])
        self.assertEqual(0, report["byStatus"]["unknown"])
        self.assertEqual({}, report["exceptionsUsed"])
        self.assertEqual(123, report["capabilityExceptions"])
        self.assertEqual({"AEXC-001": 123}, report["capabilityExceptionsUsed"])
        self.assertEqual({"OD-001"}, set(self.gate.data["ownerDecisions"]))
        for model in self.gate.data["models"]:
            for entry in model["capabilityGaps"]:
                if entry["status"] == "gap":
                    self.assertEqual("#431", entry["ticket"])
                    self.assertNotIn("evidence", entry)
                    self.assertIn("владелец", entry["reason"])
                else:
                    self.assertEqual("resolved", entry["status"])
            for row in model["rows"]:
                with self.subTest(model=model["code"], operation=row["operation"]):
                    if row["status"] == "verified":
                        self.assertTrue(row["evidence"])
                        self.assertTrue(
                            any(
                                r.startswith(("test:", "run:"))
                                for r in row["evidence"]
                            )
                        )
                    elif row["status"] == "gap":
                        self.assertEqual("#431", row["gap"]["ticket"])
                        self.assertNotIn("evidence", row)
                    else:
                        self.fail(f"{model['code']}/{row['operation']}: {row['status']}")
                    if row["operation"] != "write-settings":
                        self.assertIn("capabilityExceptions", row)
                        expected_serial = {"serialNumber": "AEXC-001"}
                        if model["code"] == "A3954":
                            expected_serial["caseSerialNumber"] = "AEXC-001"
                        self.assertEqual(expected_serial, row["capabilityExceptions"])
        for row in self.gate.data["application"]:
            self.assertEqual("verified", row["status"], row["operation"])

    def test_owner_approved_exception_is_accepted_when_its_scope_matches(self):
        self.assertEqual([], self.gate.validate())
        report = self.gate.report()
        self.assertEqual({}, report["exceptionsUsed"])
        self.assertEqual({"AEXC-001": 123}, report["capabilityExceptionsUsed"])
        self.assertEqual({"OD-001"}, set(self.gate.data["ownerDecisions"]))
        self.assertNotIn("OD-002", self.gate.data["ownerDecisions"])
        self.assertEqual(["AEXC-001"], [e["id"] for e in self.gate.exceptions])
        a3954_read = _row(
            _model(self.gate.data, "A3954"), "read-settings", "device-settings-read"
        )
        self.assertEqual("verified", a3954_read["status"])
        self.assertEqual(
            {"serialNumber": "AEXC-001", "caseSerialNumber": "AEXC-001"},
            a3954_read["capabilityExceptions"],
        )
        self.assertNotIn("exception", a3954_read)
        self.assertTrue(a3954_read["evidence"])
        a3931_read = _row(
            _model(self.gate.data, "A3931"), "read-settings", "device-settings-read"
        )
        self.assertEqual({"serialNumber": "AEXC-001"}, a3931_read["capabilityExceptions"])
        if a3931_read["status"] == "gap":
            self.assertEqual("#431", a3931_read["gap"]["ticket"])
        else:
            self.assertEqual("verified", a3931_read["status"])
            self.assertTrue(any(r.startswith(("test:", "run:")) for r in a3931_read["evidence"]))


class BaselineSnapshotTest(unittest.TestCase):
    """The historical #465 baseline map is checked separately from progress."""

    def setUp(self):
        self.baseline = load_baseline()
        self.gate = load_gate()

    def test_baseline_snapshot_is_exact_and_structurally_consistent(self):
        self.assertEqual([], baseline_errors(self.baseline, self.gate))
        counts = self.baseline["counts"]
        self.assertEqual(40, counts["models"])
        self.assertEqual(194, counts["rows"])
        self.assertEqual(167, counts["byStatus"]["verified"])
        self.assertEqual(27, counts["byStatus"]["gap"])
        self.assertEqual(0, counts["byStatus"]["exception"])
        self.assertEqual(0, counts["byStatus"]["unknown"])
        self.assertEqual(82, counts["capabilityGaps"]["total"])
        self.assertEqual(63, counts["capabilityGaps"]["resolved"])
        self.assertEqual(19, counts["capabilityGaps"]["gap"])
        self.assertEqual(46, counts["blockingA6"])

    def test_baseline_map_model_to_capability_to_rows_to_evidence_is_complete(self):
        # The baseline is a committed historical map, not derived from the live
        # matrix at test time. Every one of the 1131 capabilities names its rows,
        # and every row carries the evidence or the explicit gap reason.
        baseline = self.baseline
        self.assertEqual(40, len(baseline["models"]))
        capability_total = 0
        for code, model in baseline["models"].items():
            rows = model["rows"]
            self.assertEqual(4, len(rows), code)
            for capability, row_keys in model["capabilities"].items():
                capability_total += 1
                self.assertTrue(row_keys, f"{code}/{capability}")
                for row_key in row_keys:
                    self.assertIn(row_key, rows, f"{code}/{capability}")
                    row = rows[row_key]
                    if row["status"] == "verified":
                        self.assertTrue(row["evidence"], f"{code}/{row_key}")
                        self.assertTrue(
                            any(
                                ref.startswith(("test:", "run:"))
                                for ref in row["evidence"]
                            ),
                            f"{code}/{row_key}",
                        )
                    else:
                        self.assertEqual("gap", row["status"], f"{code}/{row_key}")
                        self.assertEqual("#431", row["gap"]["ticket"])
                        self.assertNotIn("evidence", row)
            for capability, entry in model["capabilityGaps"].items():
                self.assertIn(capability, model["capabilities"], f"{code}/{capability}")
                if entry["status"] == "resolved":
                    self.assertTrue(
                        any(
                            ref.startswith(("test:", "run:"))
                            for ref in entry["evidence"]
                        ),
                        f"{code}/{capability}",
                    )
                else:
                    self.assertEqual("gap", entry["status"])
                    self.assertNotIn("evidence", entry)
        self.assertEqual(1131, capability_total)

    def test_baseline_seven_model_rows_capabilities_and_blockers_are_exact(self):
        baseline = self.baseline
        expected_caps = {
            "A3028": {"autoPowerOff"},
            "A3029": {"autoPowerOff"},
            "A3909": {"batteryLevelLeft"},
            "A3931": {
                "leftDoublePress", "leftLongPress", "leftSinglePress",
                "rightDoublePress", "rightLongPress", "rightSinglePress",
            },
            "A3935": {
                "leftDoublePress", "leftLongPress", "leftSinglePress",
                "rightDoublePress", "rightLongPress", "rightSinglePress",
            },
            "A3951": {
                "noiseCancelingMode", "transparencyMode", "customNoiseCanceling",
            },
            "A3955": {"immersiveExperience"},
        }
        for code, caps in expected_caps.items():
            model = baseline["models"][code]
            gap_rows = {
                key for key, row in model["rows"].items() if row["status"] == "gap"
            }
            open_caps = {
                capability
                for capability, entry in model["capabilityGaps"].items()
                if entry["status"] == "gap"
            }
            self.assertEqual(caps, open_caps, code)
            expected_rows, expected_cap_count = SEVEN_MODEL_BLOCKERS[code]
            self.assertEqual(expected_rows, len(gap_rows), code)
            self.assertEqual(expected_cap_count, len(open_caps), code)
            if code == "A3909":
                self.assertEqual(
                    {
                        "read-settings/device-settings-read",
                        "read-settings-notification/notification",
                        "read-settings-widget/widget",
                    },
                    gap_rows,
                )
                self.assertEqual("verified", model["rows"]["write-settings/device-settings-write"]["status"])
                self.assertIn("batteryLevelLeft", model["capabilities"])
            elif code == "A3955":
                self.assertEqual(4, len(gap_rows))
                for key in gap_rows:
                    self.assertEqual("gap", model["rows"][key]["status"])
            else:
                self.assertEqual(4, len(gap_rows), code)
        self.assertEqual(
            46, sum(rows + caps for rows, caps in SEVEN_MODEL_BLOCKERS.values())
        )

    def test_baseline_mutations_are_rejected_in_a_copy(self):
        def drop_row(data):
            del data["models"]["A3955"]["rows"]["read-settings/device-settings-read"]

        def break_evidence(data):
            row = data["models"]["A3004"]["rows"]["read-settings/device-settings-read"]
            row["evidence"] = ["test:docs/development.md::Android"]

        def break_capability_map(data):
            model = data["models"]["A3931"]
            model["capabilities"].pop("leftSinglePress")

        def inflate_counts(data):
            data["counts"]["blockingA6"] = 45

        def add_unverified_gap_row(data):
            row = data["models"]["A3004"]["rows"]["read-settings/device-settings-read"]
            row["status"] = "gap"
            row["gap"] = {"ticket": "#431", "reason": "forged copy"}
            row.pop("evidence", None)

        for mutate in (
            drop_row, break_evidence, break_capability_map,
            inflate_counts, add_unverified_gap_row,
        ):
            with self.subTest(mutation=mutate.__name__):
                copy_data = copy.deepcopy(self.baseline)
                mutate(copy_data)
                errors = baseline_errors(copy_data, self.gate)
                self.assertNotEqual([], errors)

    def test_baseline_provenance_shas_and_driver_are_exact(self):
        for field, replacement in (
            ("baseSha", "b" * 40),
            ("matrixRevision", "c" * 40),
        ):
            with self.subTest(field=field):
                copy_data = copy.deepcopy(self.baseline)
                copy_data[field] = replacement
                errors = baseline_errors(copy_data, self.gate)
                self.assertTrue(
                    any(field in error for error in errors),
                    f"{field}: {errors}",
                )
        copy_data = copy.deepcopy(self.baseline)
        copy_data["models"]["A3028"]["legacyDriver"] = "bogus.rs"
        self.assertTrue(
            any("legacyDriver" in error for error in baseline_errors(copy_data, self.gate))
        )

    def test_baseline_structural_type_errors_are_reported_without_traceback(self):
        def replace_model(data):
            data["models"]["A3028"] = []

        def replace_rows(data):
            data["models"]["A3028"]["rows"] = []

        def replace_row_status(data):
            data["models"]["A3004"]["rows"]["read-settings/device-settings-read"]["status"] = []

        def replace_row_evidence(data):
            data["models"]["A3004"]["rows"]["read-settings/device-settings-read"]["evidence"] = [[]]

        def replace_capability_rows(data):
            data["models"]["A3028"]["capabilities"]["autoPowerOff"] = ["x", []]

        def replace_capability_gap(data):
            data["models"]["A3028"]["capabilityGaps"]["autoPowerOff"] = []

        def replace_application_row(data):
            key = next(iter(data["application"]))
            data["application"][key] = []

        for mutate in (
            replace_model,
            replace_rows,
            replace_row_status,
            replace_row_evidence,
            replace_capability_rows,
            replace_capability_gap,
            replace_application_row,
        ):
            with self.subTest(mutation=mutate.__name__):
                copy_data = copy.deepcopy(self.baseline)
                mutate(copy_data)
                errors = baseline_errors(copy_data, self.gate)
                self.assertIsInstance(errors, list)
                self.assertNotEqual([], errors)


class CurrentProgressTest(unittest.TestCase):
    """Live progress checks never freeze the matrix at its 167/27 baseline."""

    def setUp(self):
        self.baseline = load_baseline()

    def test_live_progress_is_truthful_now_and_after_gaps_close(self):
        gate = load_gate()
        self.assertEqual([], progress_errors(gate, self.baseline))
        report = gate.report()
        strict = subprocess.run(
            [sys.executable, str(SCRIPT), "--check", "--strict"],
            cwd=ROOT,
            capture_output=True,
            text=True,
            check=False,
        )
        if report["blockingA6"] > 0:
            self.assertEqual(1, strict.returncode, strict.stdout + strict.stderr)
            self.assertNotIn("green in A6 strict mode", strict.stdout)
            self.assertIn(
                f"{report['blockingA6']} blocking item(s) in A6 strict mode "
                f"({report['byStatus']['gap']} row(s), "
                f"{report['openCapabilityGaps']} open capabilityGap(s))",
                strict.stderr,
            )
        else:
            self.assertEqual(0, strict.returncode, strict.stdout + strict.stderr)
            self.assertIn("green in A6 strict mode", strict.stdout)
        a0 = subprocess.run(
            [sys.executable, str(SCRIPT), "--check"],
            cwd=ROOT,
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(0, a0.returncode, a0.stdout + a0.stderr)

    def test_progress_copy_rejects_gap_closed_without_evidence(self):
        gate = load_gate()
        gate.data = copy.deepcopy(gate.data)
        row = _row(_model(gate.data, "A3028"), "read-settings", "device-settings-read")
        row["status"] = "verified"
        row.pop("gap", None)
        row["evidence"] = []
        errors = progress_errors(gate, self.baseline)
        self.assertTrue(any("verified needs evidence" in error for error in errors), errors)
        self.assertTrue(
            any("closed gap has no test/run evidence" in error for error in errors),
            errors,
        )

    def test_progress_copy_rejects_deceptive_evidence_and_missing_rows(self):
        gate = load_gate()
        gate.data = copy.deepcopy(gate.data)
        row = _row(_model(gate.data, "A3028"), "read-settings", "device-settings-read")
        row["status"] = "verified"
        row.pop("gap", None)
        row["evidence"] = ["test:docs/development.md::Android"]
        errors = progress_errors(gate, self.baseline)
        self.assertTrue(any("test evidence" in error for error in errors), errors)

        gate = load_gate()
        gate.data = copy.deepcopy(gate.data)
        model = _model(gate.data, "A3004")
        model["rows"].remove(_row(model, "write-settings", "device-settings-write"))
        errors = progress_errors(gate, self.baseline)
        self.assertTrue(any("missing required model operation" in error for error in errors), errors)
        self.assertTrue(any("row set changed from the baseline" in error for error in errors), errors)

    def test_progress_copy_rejects_regressed_verified_row(self):
        gate = load_gate()
        gate.data = copy.deepcopy(gate.data)
        row = _row(_model(gate.data, "A3004"), "read-settings", "device-settings-read")
        row["status"] = "gap"
        row["gap"] = {"ticket": "#431", "reason": "forged regression"}
        row.pop("evidence", None)
        errors = progress_errors(gate, self.baseline)
        self.assertTrue(
            any("verified baseline row regressed" in error for error in errors), errors
        )

    def test_progress_copy_rejects_unjustified_exception_or_changed_scope(self):
        gate = load_gate()
        gate.data = copy.deepcopy(gate.data)
        row = _row(_model(gate.data, "A3004"), "read-settings", "device-settings-read")
        row["capabilityExceptions"]["ambientSoundMode"] = "AEXC-001"
        errors = progress_errors(gate, self.baseline)
        self.assertTrue(any("does not cover capability ambientSoundMode" in error for error in errors), errors)
        self.assertTrue(any("capabilityExceptions changed" in error for error in errors), errors)

        gate = load_gate()
        gate.data = copy.deepcopy(gate.data)
        gate.data["application"][0]["status"] = "exception"
        gate.data["application"][0]["exception"] = "AEXC-001"
        errors = progress_errors(gate, self.baseline)
        self.assertTrue(any("status changed from verified" in error for error in errors), errors)

    def test_progress_copy_rejects_resolved_capability_gap_without_test_evidence(self):
        gate = load_gate()
        gate.data = copy.deepcopy(gate.data)
        model = _model(gate.data, "A3028")
        entry = next(
            item for item in model["capabilityGaps"] if item["capability"] == "autoPowerOff"
        )
        entry["status"] = "resolved"
        entry["evidence"] = ["source:lib/src/api/settings.rs::is_writable"]
        errors = progress_errors(gate, self.baseline)
        self.assertTrue(any("needs test: or run: evidence" in error for error in errors), errors)
        self.assertTrue(any("lacks test/run evidence" in error for error in errors), errors)


class FinalA61StateTest(unittest.TestCase):
    """The integrated A6.1 matrix is 194/194 verified and the strict gate is green."""

    def test_final_matrix_is_194_verified_with_zero_gaps(self):
        gate = load_gate()
        baseline = load_baseline()
        self.assertEqual([], progress_errors(gate, baseline))
        report = gate.report()
        self.assertEqual(40, report["models"])
        self.assertEqual(194, report["rows"])
        self.assertEqual(160, report["modelRows"])
        self.assertEqual(34, report["applicationRows"])
        self.assertEqual(1131, report["capabilities"])
        self.assertEqual(
            {"verified": 194, "gap": 0, "exception": 0, "unknown": 0},
            report["byStatus"],
        )
        self.assertEqual(82, report["capabilityGaps"])
        self.assertEqual(82, report["resolvedCapabilityGaps"])
        self.assertEqual(0, report["openCapabilityGaps"])
        self.assertEqual(0, report["blockingA0"])
        self.assertEqual(0, report["blockingA6"])
        self.assertEqual([], report["gaps"])
        self.assertEqual(123, report["capabilityExceptions"])
        self.assertEqual({"AEXC-001": 123}, report["capabilityExceptionsUsed"])
        self.assertEqual({}, report["exceptionsUsed"])
        self.assertEqual(["OD-001"], list(gate.data["ownerDecisions"]))
        # The immutable baseline still records the starting 167/27/19 (46 blocking).
        self.assertEqual(167, baseline["counts"]["byStatus"]["verified"])
        self.assertEqual(27, baseline["counts"]["byStatus"]["gap"])
        self.assertEqual(19, baseline["counts"]["capabilityGaps"]["gap"])
        self.assertEqual(46, baseline["counts"]["blockingA6"])

    def test_a0_and_strict_gates_are_green_on_the_final_matrix(self):
        for arguments, marker in (
            (("--check",), "green in A0 mode"),
            (("--check", "--strict"), "green in A6 strict mode"),
        ):
            with self.subTest(arguments=arguments):
                result = subprocess.run(
                    [sys.executable, str(SCRIPT), *arguments],
                    cwd=ROOT,
                    capture_output=True,
                    text=True,
                    check=False,
                )
                self.assertEqual(0, result.returncode, result.stdout + result.stderr)
                self.assertIn(marker, result.stdout)

    def test_final_surface_snapshot_has_the_new_state_backed_rows(self):
        snapshot = json.loads(
            (
                ROOT
                / "android/app/src/test/resources/android-parity-snapshots.json"
            ).read_text(encoding="utf-8")
        )
        self.assertEqual(40, len(snapshot["models"]))
        self.assertEqual(
            1079,
            sum(len(model["catalog"]) for model in snapshot["models"].values()),
        )
        a3951 = {
            entry["settingId"] for entry in snapshot["models"]["A3951"]["catalog"]
        }
        self.assertTrue(
            {"noiseCancelingMode", "transparencyMode", "customNoiseCanceling"}
            <= a3951
        )
        a3955 = next(
            entry
            for entry in snapshot["models"]["A3955"]["catalog"]
            if entry["settingId"] == "immersiveExperience"
        )
        self.assertEqual("action", a3955["kind"])
        self.assertEqual("actionSelect", a3955["setting"]["type"])
        self.assertNotIn("value", a3955["setting"])

    def test_final_fixture_registry_has_all_59_records(self):
        registry = json.loads(FIXTURES_PATH.read_text(encoding="utf-8"))
        ids = [record["id"] for record in registry["fixtures"]]
        self.assertEqual(59, len(ids))
        self.assertEqual(59, len(set(ids)))
        counts = {}
        for record in registry["fixtures"]:
            counts[record["model"]] = counts.get(record["model"], 0) + 1
        self.assertEqual(
            {
                "A3028": 4,
                "A3029": 3,
                "A3909": 8,
                "A3931": 18,
                "A3935": 18,
                "A3951": 4,
                "A3955": 4,
            },
            counts,
        )

    def test_final_copy_rejects_a_removed_row_or_unconfirmed_evidence(self):
        gate = load_gate()
        gate.data = copy.deepcopy(gate.data)
        model = _model(gate.data, "A3951")
        model["rows"].remove(_row(model, "write-settings", "device-settings-write"))
        errors = progress_errors(gate, load_baseline())
        self.assertTrue(
            any("missing required model operation" in error for error in errors), errors
        )

        gate = load_gate()
        gate.data = copy.deepcopy(gate.data)
        row = _row(_model(gate.data, "A3951"), "read-settings", "device-settings-read")
        row["evidence"] = []
        errors = progress_errors(gate, load_baseline())
        self.assertTrue(any("verified needs evidence" in error for error in errors), errors)

        gate = load_gate()
        gate.data = copy.deepcopy(gate.data)
        row = _row(_model(gate.data, "A3955"), "write-settings", "device-settings-write")
        row["evidence"] = ["source:lib/src/api/settings.rs::is_writable"]
        errors = progress_errors(gate, load_baseline())
        self.assertTrue(
            any("verified needs test: or run: evidence" in error for error in errors),
            errors,
        )

    def test_final_copy_rejects_a_false_test_reference(self):
        gate = load_gate()
        gate.data = copy.deepcopy(gate.data)
        row = _row(_model(gate.data, "A3951"), "read-settings", "device-settings-read")
        row["evidence"] = [
            "test:android/src/modular/parity_a3951_tests.rs::missingFinalA61Test"
        ]
        errors = progress_errors(gate, load_baseline())
        self.assertTrue(any("test evidence" in error for error in errors), errors)

    def test_final_copy_rejects_an_undeclared_exception_masking_a_row(self):
        gate = load_gate()
        gate.data = copy.deepcopy(gate.data)
        row = _row(_model(gate.data, "A3951"), "write-settings", "device-settings-write")
        row["status"] = "exception"
        row["exception"] = "AEXC-099"
        row["evidence"] = ["source:lib/src/api/settings.rs::is_writable"]
        errors = progress_errors(gate, load_baseline())
        self.assertTrue(
            any("AEXC-099" in error or "exception" in error for error in errors), errors
        )


class FixtureContractTest(unittest.TestCase):
    """The shared fixture format for virtual acceptance (#465)."""

    def setUp(self):
        self.contract = load_contract()
        self.gate = load_gate()

    def valid_fixture(self):
        return {
            "id": "a3028.autoPowerOff.67b-reconstruction",
            "model": "A3028",
            "capability": "autoPowerOff",
            "state": {
                "variant": "67-byte family state with reconstructed ExtraFields",
                "lengthBytes": 67,
                "firmware": "02.30",
                "tws": "disconnected",
                "flags": {"buttonsEnabled": False, "autoPowerOffExtraFields": True},
                "unknownOrAbsent": [
                    "ExtraFields reconstructed from legacy layout, not a hardware capture",
                ],
            },
            "provenance": {
                "kind": "reconstruction",
                "legacySource": {
                    "path": "lib/src/devices/soundcore/a3028/packets/state_update_packet.rs",
                    "symbol": "A3028StateUpdatePacket",
                    "revision": "7e90bb787a6f7a4f925f1c10a98f48f4b5006413",
                    "link": "https://github.com/SckraT/OpenSCL4/blob/7e90bb787a6f7a4f925f1c10a98f48f4b5006413/lib/src/devices/soundcore/a3028/packets/state_update_packet.rs",
                },
                "origin": "Reconstructed from the documented legacy ExtraFields layout; synthetic serial and recomputed checksum.",
                "masking": "Serial replaced with the synthetic model-prefixed value; no MAC or source identifiers.",
                "basis": [
                    "source:lib/src/devices/soundcore/a3028/packets/state_update_packet.rs::ExtraFields",
                    "doc:core/data/README.md::A3028 and A3029 state reference",
                    "fixture:core/data/a3028-a3029-mode-reference.json::legacyRevision",
                ],
            },
            "expected": {
                "availability": {"state": "Available"},
                "read": {"state": "present", "value": "disabled"},
                "write": {
                    "state": "available",
                    "command": "01 86",
                    "outboundBody": [0, 8],
                    "outcome": "Applied",
                    "stateAfter": {"autoPowerOff": "disabled"},
                },
                "basis": [
                    "doc:core/data/README.md::A3028 and A3029 state reference",
                ],
            },
            "evidenceBoundary": (
                "Reconstructed ExtraFields fixture from the legacy layout; not a hardware "
                "capture and not an independent RFCOMM measurement."
            ),
            "test": (
                "test:android/src/modular/parity_tests.rs::"
                "all_forty_models_match_the_reference_snapshot_availability_and_publish_the_surface_fixture"
            ),
        }

    def valid_ack_fixture(self):
        record = self.valid_fixture()
        record.update({
            "id": "a3955.immersiveExperience.ack-only",
            "model": "A3955",
            "capability": "immersiveExperience",
            "state": {
                "variant": (
                    "155-byte masked legacy A3955 state body (165-byte 01 01 frame); "
                    "firmware 01.61; immersive value is not readable"
                ),
                "lengthBytes": 155,
                "firmware": "01.61",
                "tws": "connected",
                "flags": {"immersiveExperienceReadable": False},
                "unknownOrAbsent": ["immersiveExperience actual value is unknown"],
                "bytesReference": "core/data/a3955-state.bin",
            },
            "provenance": {
                "kind": "legacy_reference",
                "legacySource": {
                    "path": "lib/src/devices/soundcore/a3955/packets/outbound.rs",
                    "symbol": "set_immersive_experience",
                    "revision": "1791f1518581271f95247272c05903b50df616b0",
                    "link": "https://github.com/SckraT/OpenSCL4/blob/1791f1518581271f95247272c05903b50df616b0/lib/src/devices/soundcore/a3955/packets/outbound.rs",
                },
                "origin": (
                    "State body: core/data/a3955-state.bin is the masked 155-byte body "
                    "of the 165-byte legacy 01 01 test vector with_packet_from_firmware_1_6_1 "
                    "in lib/src/devices/soundcore/a3955.rs at legacy revision "
                    "1791f1518581271f95247272c05903b50df616b0 (firmware 01.61 on both earbuds). "
                    "Write: legacy OpenSCL4 builder set_immersive_experience at the same "
                    "revision for command 12 81 with a one-byte body; no readable field exists."
                ),
                "masking": (
                    "The legacy test vector's real serial at body offsets 16-31 is replaced "
                    "with the synthetic model-prefixed value documented in core/data/README.md "
                    "and the frame checksum is recalculated; no real serial, MAC or peer "
                    "identifier is published. The state is a 155-byte body inside a 165-byte "
                    "full 01 01 frame (5-byte header, 2-byte command, 2-byte frame-length "
                    "field A5 00, 155-byte body, 1-byte checksum). The 12 81 write body is "
                    "one byte and contains no identifiers; its full outbound frame is 11 "
                    "bytes (5-byte header, 2-byte command, 2-byte frame-length field 0B 00, "
                    "1-byte body, 1-byte checksum)."
                ),
                "basis": [
                    "doc:core/data/README.md::A3947 and A3955 state reference",
                    "source:lib/src/devices/soundcore/a3955.rs::with_packet_from_firmware_1_6_1",
                    "source:lib/src/devices/soundcore/a3955/packets/outbound.rs::set_immersive_experience",
                ],
            },
            "expected": {
                "availability": {"state": "Available"},
                "read": {"state": "unknown"},
                "write": {
                    "state": "available",
                    "command": "12 81",
                    "outboundBody": [0],
                    "outcome": "Accepted",
                },
                "basis": [
                    "doc:core/data/README.md::A3947 and A3955 state reference",
                    "source:lib/src/devices/soundcore/a3955/packets/outbound.rs::set_immersive_experience",
                ],
            },
            "evidenceBoundary": (
                "Legacy-derived state and command fixture; the state is a masked 155-byte "
                "body from a 165-byte legacy 01 01 test vector and does not report the "
                "immersive value, so this is not a hardware capture and cannot confirm a "
                "current mode."
            ),
            "test": (
                "test:android/src/modular/parity_tests.rs::"
                "all_forty_models_match_the_reference_snapshot_availability_and_publish_the_surface_fixture"
            ),
        })
        return record

    def test_ack_only_acceptance_is_scoped_to_a3955_immersive_experience(self):
        self.assertEqual(
            [], self.contract.validate_fixture_record(self.valid_ack_fixture(), ROOT)
        )
        confirmed = copy.deepcopy(self.valid_ack_fixture())
        confirmed["expected"]["write"]["outcome"] = "Unconfirmed"
        self.assertEqual(
            [], self.contract.validate_fixture_record(confirmed, ROOT)
        )
        # Read-back requirement: a non-A3955 capability cannot use ACK-only outcomes.
        for outcome in ("Accepted", "Unconfirmed"):
            with self.subTest(model="A3028", outcome=outcome):
                record = copy.deepcopy(self.valid_fixture())
                record["expected"]["write"]["outcome"] = outcome
                record["expected"]["write"].pop("stateAfter", None)
                errors = self.contract.validate_fixture_record(record, ROOT)
                self.assertTrue(
                    any("ACK-only" in error or "A3955" in error for error in errors),
                    errors,
                )
        # Even with a fabricated stateAfter, ACK-only is forbidden for A3028.
        fabricated = copy.deepcopy(self.valid_fixture())
        fabricated["expected"]["write"]["outcome"] = "Accepted"
        self.assertNotEqual(
            [], self.contract.validate_fixture_record(fabricated, ROOT)
        )
        # A3955 immersiveExperience may not claim an Applied/confirmed value.
        applied = copy.deepcopy(self.valid_ack_fixture())
        applied["expected"]["write"]["outcome"] = "Applied"
        applied["expected"]["write"]["stateAfter"] = {"immersiveExperience": "GamingMode"}
        self.assertNotEqual(
            [], self.contract.validate_fixture_record(applied, ROOT)
        )
        # ACK-only carries no confirmed stateAfter and reads unknown, not present.
        with_state = copy.deepcopy(self.valid_ack_fixture())
        with_state["expected"]["write"]["stateAfter"] = {"immersiveExperience": "MovieMode"}
        self.assertNotEqual(
            [], self.contract.validate_fixture_record(with_state, ROOT)
        )
        present = copy.deepcopy(self.valid_ack_fixture())
        present["expected"]["read"] = {"state": "present", "value": "GamingMode"}
        self.assertNotEqual(
            [], self.contract.validate_fixture_record(present, ROOT)
        )
        # AlreadyInState is a read-back outcome and requires stateAfter.
        already = copy.deepcopy(self.valid_fixture())
        already["expected"]["write"]["outcome"] = "AlreadyInState"
        self.assertEqual(
            [], self.contract.validate_fixture_record(already, ROOT)
        )
        already_missing = copy.deepcopy(already)
        already_missing["expected"]["write"].pop("stateAfter", None)
        self.assertNotEqual(
            [], self.contract.validate_fixture_record(already_missing, ROOT)
        )

    def test_a3955_ack_only_negative_availability_variants_are_valid(self):
        for state, reason in (
            ("Unavailable", "RequiresBothEarbuds"),
            ("ReadOnly", "NoReadBack"),
            ("Absent", "no readable field"),
        ):
            for read_state in ("absent", "not_applicable"):
                for write in (
                    {"state": "not_applicable", "outcome": "NotApplicable"},
                    {"state": "refused", "outcome": "RejectedBeforeFrame"},
                ):
                    with self.subTest(state=state, read=read_state, write=write["state"]):
                        record = copy.deepcopy(self.valid_ack_fixture())
                        record["expected"]["availability"] = {
                            "state": state,
                            "reason": reason,
                        }
                        record["expected"]["read"] = {"state": read_state}
                        record["expected"]["write"] = write
                        errors = self.contract.validate_fixture_record(record, ROOT)
                        self.assertEqual([], errors, f"{state}/{read_state}/{write}: {errors}")

    def test_a3955_negative_availability_rejects_invented_value_or_write(self):
        for state, reason in (
            ("Unavailable", "RequiresBothEarbuds"),
            ("ReadOnly", "NoReadBack"),
            ("Absent", "no readable field"),
        ):
            with self.subTest(state=state, read="unknown"):
                record = copy.deepcopy(self.valid_ack_fixture())
                record["expected"]["availability"] = {"state": state, "reason": reason}
                record["expected"]["read"] = {"state": "unknown"}
                record["expected"]["write"] = {
                    "state": "not_applicable",
                    "outcome": "NotApplicable",
                }
                self.assertNotEqual(
                    [], self.contract.validate_fixture_record(record, ROOT)
                )
            with self.subTest(state=state, read="present"):
                record = copy.deepcopy(self.valid_ack_fixture())
                record["expected"]["availability"] = {"state": state, "reason": reason}
                record["expected"]["read"] = {"state": "present", "value": "GamingMode"}
                record["expected"]["write"] = {
                    "state": "not_applicable",
                    "outcome": "NotApplicable",
                }
                self.assertNotEqual(
                    [], self.contract.validate_fixture_record(record, ROOT)
                )
            with self.subTest(state=state, write="available"):
                record = copy.deepcopy(self.valid_ack_fixture())
                record["expected"]["availability"] = {"state": state, "reason": reason}
                record["expected"]["read"] = {"state": "absent"}
                record["expected"]["write"] = {
                    "state": "available",
                    "command": "12 81",
                    "outboundBody": [0],
                    "outcome": "Accepted",
                }
                self.assertNotEqual(
                    [], self.contract.validate_fixture_record(record, ROOT)
                )

    def test_a3955_available_still_requires_unknown_and_ack_only(self):
        self.assertEqual(
            [], self.contract.validate_fixture_record(self.valid_ack_fixture(), ROOT)
        )
        for outcome in ("Accepted", "Unconfirmed"):
            with self.subTest(outcome=outcome):
                record = copy.deepcopy(self.valid_ack_fixture())
                record["expected"]["write"]["outcome"] = outcome
                self.assertEqual(
                    [], self.contract.validate_fixture_record(record, ROOT)
                )
        applied = copy.deepcopy(self.valid_ack_fixture())
        applied["expected"]["write"]["outcome"] = "Applied"
        applied["expected"]["write"]["stateAfter"] = {"immersiveExperience": "GamingMode"}
        self.assertNotEqual(
            [], self.contract.validate_fixture_record(applied, ROOT)
        )
        present = copy.deepcopy(self.valid_ack_fixture())
        present["expected"]["read"] = {"state": "present", "value": "GamingMode"}
        self.assertNotEqual(
            [], self.contract.validate_fixture_record(present, ROOT)
        )
        with_state = copy.deepcopy(self.valid_ack_fixture())
        with_state["expected"]["write"]["stateAfter"] = {"immersiveExperience": "MovieMode"}
        self.assertNotEqual(
            [], self.contract.validate_fixture_record(with_state, ROOT)
        )

    def test_oracle_anchors_are_exact_and_new_oracle_files_are_not_allowed(self):
        for reference in (
            "doc:core/data/README.md::the",
            "doc:core/data/README.md::A3028 and A3029",
            "doc:core/data/README.md",
            "fixture:core/data/a3028-a3029-mode-reference.json::legacy",
            "fixture:core/data/a3028-a3029-mode-reference.json::the",
            "fixture:core/data/a3028-a3029-mode-reference.json",
        ):
            with self.subTest(reference=reference):
                record = copy.deepcopy(self.valid_fixture())
                record["expected"]["basis"] = [reference]
                errors = self.contract.validate_fixture_record(record, ROOT)
                self.assertNotEqual([], errors, reference)
        # A ticket cannot introduce a new core/data oracle file on its own.
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for name in ("lib", "android"):
                try:
                    os.symlink(ROOT / name, root / name, target_is_directory=True)
                except OSError:
                    subprocess.run(
                        ["cmd", "/c", "mklink", "/J", str(root / name), str(ROOT / name)],
                        capture_output=True,
                        text=True,
                        check=True,
                    )
            docs = root / "docs"
            docs.mkdir()
            for name in (
                "model-parity-android.json",
                "model-parity-1.2.json",
                "model-parity-surfaces.json",
                "model-parity-android-exceptions.md",
                "model-parity-android.md",
                "model-parity-android-fixtures.json",
            ):
                shutil.copyfile(ROOT / "docs" / name, docs / name)
            core_data = root / "core" / "data"
            core_data.mkdir(parents=True)
            for name in ("README.md", "a3028-a3029-mode-reference.json"):
                shutil.copyfile(ROOT / "core" / "data" / name, core_data / name)
            (core_data / "ticket-created-oracle.json").write_text(
                '{"anchor": "ticket-created"}\n', encoding="utf-8"
            )
            record = copy.deepcopy(self.valid_fixture())
            record["expected"]["basis"] = [
                "fixture:core/data/ticket-created-oracle.json::anchor"
            ]
            errors = self.contract.validate_fixture_record(record, root)
            self.assertTrue(
                any("pinned" in error or "allowlist" in error for error in errors),
                errors,
            )

    def test_availability_read_write_consistency_is_enforced(self):
        def variant(**changes):
            record = copy.deepcopy(self.valid_fixture())
            for path, value in changes.items():
                target = record["expected"]
                for part in path.split("__")[:-1]:
                    target = target[part]
                key = path.split("__")[-1]
                if value is MISSING:
                    target.pop(key, None)
                else:
                    target[key] = value
            return record

        unavailable_inconsistent = variant(
            availability={"state": "Unavailable", "reason": "RequiresBothEarbuds"}
        )
        errors = self.contract.validate_fixture_record(unavailable_inconsistent, ROOT)
        self.assertNotEqual([], errors)
        self.assertTrue(any("availability" in error for error in errors), errors)
        unavailable_consistent = variant(
            availability={"state": "Unavailable", "reason": "RequiresBothEarbuds"},
            read={"state": "absent"},
            write={"state": "not_applicable", "outcome": "NotApplicable"},
        )
        self.assertEqual(
            [], self.contract.validate_fixture_record(unavailable_consistent, ROOT)
        )
        unavailable_absent_with_write = variant(
            availability={"state": "Unavailable", "reason": "RequiresBothEarbuds"},
            read={"state": "absent"},
        )
        self.assertNotEqual(
            [],
            self.contract.validate_fixture_record(unavailable_absent_with_write, ROOT),
        )
        readonly_applied = variant(
            availability={"state": "ReadOnly", "reason": "RequiresBothEarbuds"}
        )
        self.assertNotEqual(
            [], self.contract.validate_fixture_record(readonly_applied, ROOT)
        )
        readonly_consistent = variant(
            availability={"state": "ReadOnly", "reason": "RequiresBothEarbuds"},
            read={"state": "present", "value": "disabled"},
            write={"state": "not_applicable", "outcome": "NotApplicable"},
        )
        self.assertEqual(
            [], self.contract.validate_fixture_record(readonly_consistent, ROOT)
        )
        readonly_refused = variant(
            availability={"state": "ReadOnly", "reason": "RequiresBothEarbuds"},
            read={"state": "present", "value": "disabled"},
            write={"state": "refused", "outcome": "RejectedBeforeFrame"},
        )
        self.assertEqual(
            [], self.contract.validate_fixture_record(readonly_refused, ROOT)
        )
        readonly_absent = variant(
            availability={"state": "ReadOnly", "reason": "RequiresBothEarbuds"},
            read={"state": "absent"},
            write={"state": "not_applicable", "outcome": "NotApplicable"},
        )
        self.assertNotEqual(
            [], self.contract.validate_fixture_record(readonly_absent, ROOT)
        )
        absent_present = variant(availability={"state": "Absent", "reason": "no field"})
        self.assertNotEqual(
            [], self.contract.validate_fixture_record(absent_present, ROOT)
        )
        unknown_non_ack = variant(read={"state": "unknown"})
        self.assertNotEqual(
            [], self.contract.validate_fixture_record(unknown_non_ack, ROOT)
        )
        refused_with_state = variant(
            availability={"state": "ReadOnly", "reason": "RequiresBothEarbuds"},
            read={"state": "present", "value": "disabled"},
            write={
                "state": "refused",
                "outcome": "RejectedBeforeFrame",
                "stateAfter": {"autoPowerOff": "disabled"},
            },
        )
        self.assertNotEqual(
            [], self.contract.validate_fixture_record(refused_with_state, ROOT)
        )
        available_refused = variant(
            write={
                "state": "refused",
                "outcome": "RejectedBeforeFrame",
                "command": "01 86",
            }
        )
        self.assertEqual(
            [], self.contract.validate_fixture_record(available_refused, ROOT)
        )

    def test_privacy_literals_and_serial_capabilities_are_rejected(self):
        for name, mutate, expected in (
            (
                "MAC literal",
                lambda r: r.__setitem__("notes", "probe 02:00:00:00:00:01"),
                "MAC",
            ),
            (
                "local absolute path",
                lambda r: r.__setitem__("notes", "source D:\\private\\capture.bin"),
                "local absolute path",
            ),
            (
                "serial-like literal",
                lambda r: r.__setitem__("notes", "capture 3955TEST00000000"),
                "serial",
            ),
            (
                "serial capability",
                lambda r: r.__setitem__("capability", "serialNumber"),
                "privacy exception",
            ),
        ):
            with self.subTest(case=name):
                record = copy.deepcopy(self.valid_fixture())
                mutate(record)
                errors = self.contract.validate_fixture_record(record, ROOT)
                self.assertNotEqual([], errors, name)
                self.assertTrue(
                    any(expected.lower() in error.lower() for error in errors),
                    errors,
                )

    def test_structural_wrong_types_return_errors_not_type_errors(self):
        for path, value in (
            ("model", []),
            ("capability", []),
            ("id", []),
            ("provenance", []),
            ("expected", []),
            ("state", []),
        ):
            with self.subTest(path=path):
                record = copy.deepcopy(self.valid_fixture())
                record[path] = value
                errors = self.contract.validate_fixture_record(record, ROOT)
                self.assertIsInstance(errors, list)
                self.assertNotEqual([], errors)
        for registry in (
            {"schemaVersion": 1, "fixtures": "not-a-list"},
            {"schemaVersion": 1, "fixtures": [{"id": ["x"], "model": [], "capability": []}]},
        ):
            with self.subTest(registry=registry):
                errors = self.contract.validate_fixture_registry_data(registry, ROOT)
                self.assertIsInstance(errors, list)
                self.assertNotEqual([], errors)

    def test_committed_fixture_registry_and_format_are_valid(self):
        self.assertEqual([], self.contract.validate_fixture_registry(ROOT))
        registry = json.loads(FIXTURES_PATH.read_text(encoding="utf-8"))
        self.assertEqual(1, registry["schemaVersion"])
        self.assertIsInstance(registry["fixtures"], list)

    def test_committed_binary_backed_fixture_lengths_match_decoded_frames(self):
        registry = json.loads(FIXTURES_PATH.read_text(encoding="utf-8"))
        self.assertEqual(
            [], self.contract.validate_fixture_registry_data(registry, ROOT)
        )
        binary_records = [
            record
            for record in registry["fixtures"]
            if isinstance(record.get("state"), dict)
            and "bytesReference" in record["state"]
        ]
        self.assertEqual(
            {"A3909": 8, "A3951": 4, "A3955": 4},
            {
                model: sum(1 for record in binary_records if record["model"] == model)
                for model in ("A3909", "A3951", "A3955")
            },
        )
        for record in binary_records:
            with self.subTest(fixture=record["id"]):
                state = record["state"]
                reference = state["bytesReference"]
                self.assertTrue(reference.startswith("core/data/"), reference)
                frame = (ROOT / reference).read_bytes()
                # The inbound 01 01 frame is 5-byte header + 2-byte command +
                # 2-byte frame length + body + 1-byte checksum.
                self.assertEqual(len(frame), int.from_bytes(frame[7:9], "little"))
                self.assertEqual((sum(frame[:-1]) & 0xFF), frame[-1])
                self.assertEqual(state["lengthBytes"], len(frame) - 10)

    def test_a_deliberately_wrong_fixture_length_fails_validation_on_a_copy(self):
        registry = json.loads(FIXTURES_PATH.read_text(encoding="utf-8"))
        altered = copy.deepcopy(registry)
        wrong_ids = []
        for record in altered["fixtures"]:
            state = record["state"]
            if "bytesReference" not in state:
                continue
            wrong_ids.append(record["id"])
            if record["id"] == "a3955.immersiveExperience.ack-disabled":
                # The reported PR #478 P3 regression: 165 is the full 01 01
                # frame length, not the 155-byte state body.
                state["lengthBytes"] = 165
            else:
                state["lengthBytes"] += 10
        self.assertEqual(16, len(wrong_ids))
        errors = self.contract.validate_fixture_registry_data(altered, ROOT)
        for fixture_id in wrong_ids:
            with self.subTest(fixture=fixture_id):
                matching = [
                    error
                    for error in errors
                    if fixture_id in error and "body length" in error
                ]
                self.assertTrue(matching, errors)
        self.assertTrue(
            any(
                "a3955.immersiveExperience.ack-disabled" in error
                and "155" in error
                and "165" in error
                for error in errors
            ),
            errors,
        )
        # The same altered copy must still be rejected by the record validator.
        a3955 = next(
            record
            for record in altered["fixtures"]
            if record["id"] == "a3955.immersiveExperience.ack-disabled"
        )
        self.assertTrue(
            any(
                "body length" in error
                for error in self.contract.validate_fixture_record(a3955, ROOT)
            )
        )

    def test_a3955_fixtures_use_body_length_and_explicit_masking_provenance(self):
        registry = json.loads(FIXTURES_PATH.read_text(encoding="utf-8"))
        records = [
            record for record in registry["fixtures"] if record["model"] == "A3955"
        ]
        self.assertEqual(4, len(records))
        for record in records:
            with self.subTest(fixture=record["id"]):
                state = record["state"]
                provenance = record["provenance"]
                self.assertEqual(155, state["lengthBytes"])
                self.assertEqual(
                    "core/data/a3955-state.bin", state["bytesReference"]
                )
                self.assertIn("155-byte", state["variant"])
                self.assertIn("165-byte", state["variant"])
                self.assertNotIn("165-byte measured", state["variant"])
                self.assertEqual("01.61", state["firmware"])
                self.assertEqual("legacy_reference", provenance["kind"])
                self.assertIn(
                    "core/data/a3955-state.bin", provenance["origin"]
                )
                self.assertIn(
                    "with_packet_from_firmware_1_6_1", provenance["origin"]
                )
                self.assertIn(
                    "1791f1518581271f95247272c05903b50df616b0",
                    provenance["origin"],
                )
                self.assertTrue(
                    any(
                        reference.endswith(
                            "::with_packet_from_firmware_1_6_1"
                        )
                        for reference in provenance["basis"]
                    )
                )
                masking = provenance["masking"].lower()
                self.assertIn("synthetic", masking)
                self.assertIn("serial", masking)
                self.assertIn("155-byte", masking)
                self.assertIn("165-byte", masking)
                self.assertIn("one byte", masking)
                self.assertIn("11 bytes", masking)
                for field in (
                    state["variant"],
                    provenance["origin"],
                    provenance["masking"],
                    record["evidenceBoundary"],
                ):
                    self.assertNotIn("six-byte", field.lower())
                self.assertIn("not a hardware capture", record["evidenceBoundary"])
                write = record["expected"]["write"]
                self.assertEqual("12 81", write["command"])
                self.assertEqual(1, len(write["outboundBody"]))
                self.assertIn(write["outcome"], ("Accepted", "Unconfirmed"))

    def test_binary_oracle_validation_rejects_bad_references_and_frames(self):
        for name, reference, expected in (
            (
                "missing A3955 binary reference",
                None,
                "bytesReference",
            ),
            (
                "unpinned binary oracle",
                "core/data/a9999-state.bin",
                "pinned",
            ),
            (
                "parent-relative path",
                "../core/data/a3955-state.bin",
                "repository-relative",
            ),
            (
                "pinned binary is not a state frame",
                "core/data/a3947-eq-write.bin",
                "01 01 state frame",
            ),
            (
                "pinned command is not a state frame",
                "core/data/a3951-ldac.bin",
                "01 01 state frame",
            ),
            (
                "wrong model binary oracle",
                "core/data/a3951-state.bin",
                "body length",
            ),
        ):
            with self.subTest(case=name):
                record = copy.deepcopy(self.valid_ack_fixture())
                if reference is None:
                    record["state"].pop("bytesReference")
                else:
                    record["state"]["bytesReference"] = reference
                errors = self.contract.validate_fixture_record(record, ROOT)
                self.assertNotEqual([], errors, name)
                self.assertTrue(
                    any(expected.lower() in error.lower() for error in errors),
                    errors,
                )
        frame = (ROOT / "core/data/a3955-state.bin").read_bytes()
        body, error = self.contract._decode_state_frame(frame)
        self.assertIsNone(error)
        self.assertEqual(155, len(body))
        _, error = self.contract._decode_state_frame(
            frame[:-1] + bytes([frame[-1] ^ 1])
        )
        self.assertIn("checksum", error or "")
        wrong_length = (
            frame[:7] + (len(frame) - 1).to_bytes(2, "little") + frame[9:]
        )
        _, error = self.contract._decode_state_frame(wrong_length)
        self.assertIn("frame length", error or "")

    def test_a_complete_reconstruction_record_is_accepted(self):
        self.assertEqual(
            [], self.contract.validate_fixture_record(self.valid_fixture(), ROOT)
        )

    def test_reconstruction_and_state_provenance_are_explicit(self):
        mutations = [
            ("unmarked reconstruction", lambda r: r["provenance"].__setitem__("kind", "independent_reference")),
            ("missing legacy revision", lambda r: r["provenance"]["legacySource"].pop("revision")),
            ("missing origin", lambda r: r["provenance"].__setitem__("origin", " ")),
            ("missing masking", lambda r: r["provenance"].__setitem__("masking", "")),
            ("missing state length", lambda r: r["state"].pop("lengthBytes")),
            ("invalid tws", lambda r: r["state"].__setitem__("tws", "maybe")),
            ("missing flags", lambda r: r["state"].__setitem__("flags", {})),
            ("missing firmware", lambda r: r["state"].__setitem__("firmware", "")),
            ("missing expected availability", lambda r: r["expected"].pop("availability")),
            ("missing expected basis", lambda r: r["expected"].__setitem__("basis", [])),
            ("missing provenance basis", lambda r: r["provenance"].__setitem__("basis", [])),
            ("hardware capture without reference", lambda r: r["provenance"].__setitem__("kind", "hardware_capture")),
            ("present read without value", lambda r: r["expected"]["read"].pop("value")),
            ("absent read with value", lambda r: (r["expected"]["read"].__setitem__("state", "absent"), r["expected"]["read"].__setitem__("value", "x"))),
            ("applied write without body", lambda r: r["expected"]["write"].__setitem__("outboundBody", None)),
            ("refused write with body", lambda r: (r["expected"]["write"].__setitem__("state", "refused"), r["expected"]["write"].__setitem__("outcome", "RejectedBeforeFrame"))),
            ("applied write without stateAfter", lambda r: r["expected"]["write"].pop("stateAfter")),
            ("test points at document", lambda r: r.__setitem__("test", "test:docs/development.md::Android")),
        ]
        for name, mutate in mutations:
            with self.subTest(mutation=name):
                record = copy.deepcopy(self.valid_fixture())
                mutate(record)
                errors = self.contract.validate_fixture_record(record, ROOT)
                self.assertNotEqual([], errors, name)

    def test_basis_must_be_outside_code_under_test_and_resolve(self):
        for reference in (
            "fixture:transports/mock/src/lib.rs::LoopbackLink",
            "source:lib/src/client/catalog.rs::catalog",
            "source:core/crates/session/src/lib.rs::SessionHandle",
            "source:android/src/modular/parity_tests.rs::all_forty_models_match_the_reference_snapshot_availability_and_publish_the_surface_fixture",
            "doc:docs/does-not-exist.md::missing",
            "doc:docs/model-parity-android.md::контракт",
            "doc:docs/evidence/446-tray-panel-acceptance.md::Windows tray panel rerun",
            "fixture:docs/model-parity-android.md::# Android",
            "fixture:docs/evidence/446-tray-panel-acceptance.md::Windows tray panel rerun",
            "test:scripts/tests/test_model_parity_android.py::ValidDocumentTest.test_document_is_structurally_valid",
        ):
            with self.subTest(reference=reference):
                record = copy.deepcopy(self.valid_fixture())
                record["expected"]["basis"] = [reference]
                errors = self.contract.validate_fixture_record(record, ROOT)
                self.assertNotEqual([], errors, reference)
        record = copy.deepcopy(self.valid_fixture())
        record["provenance"]["basis"] = ["source:lib/src/client/catalog.rs::catalog"]
        self.assertNotEqual(
            [], self.contract.validate_fixture_record(record, ROOT)
        )

    def test_registry_mutations_reject_duplicates_unknown_ids_and_bad_test(self):
        record = self.valid_fixture()
        registry = {"schemaVersion": 1, "fixtures": [record]}
        self.assertEqual(
            [], self.contract.validate_fixture_registry_data(registry, ROOT)
        )
        duplicate = copy.deepcopy(registry)
        duplicate["fixtures"].append(copy.deepcopy(record))
        self.assertTrue(
            any(
                "duplicate" in error
                for error in self.contract.validate_fixture_registry_data(duplicate, ROOT)
            )
        )
        unknown = copy.deepcopy(registry)
        unknown["fixtures"][0]["model"] = "ZZZZZ"
        self.assertNotEqual(
            [], self.contract.validate_fixture_registry_data(unknown, ROOT)
        )
        bad_test = copy.deepcopy(registry)
        bad_test["fixtures"][0]["test"] = (
            "test:android/src/modular/parity_tests.rs::missingFixtureTest"
        )
        self.assertNotEqual(
            [], self.contract.validate_fixture_registry_data(bad_test, ROOT)
        )


class HandoffContractTest(unittest.TestCase):
    """Structured per-ticket handoff for the integrator (#465)."""

    def setUp(self):
        self.contract = load_contract()
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.root = make_copy_root(self._tmp.name, mutate=reopen_a3028_gaps)

    def valid_handoff(self):
        test = (
            "test:android/src/modular/parity_tests.rs::"
            "all_forty_models_match_the_reference_snapshot_availability_and_publish_the_surface_fixture"
        )
        return {
            "ticket": "#466",
            "contractSha": "a" * 40,
            "models": [
                {
                    "code": "A3028",
                    "rows": [
                        {
                            "operation": "read-settings",
                            "callSite": "device-settings-read",
                            "status": "verified",
                            "evidence": [test],
                        },
                        {
                            "operation": "write-settings",
                            "callSite": "device-settings-write",
                            "status": "verified",
                            "evidence": [test],
                        },
                    ],
                    "capabilityGaps": [
                        {
                            "capability": "autoPowerOff",
                            "status": "resolved",
                            "evidence": [test],
                        }
                    ],
                }
            ],
            "fixtures": [],
        }

    def test_valid_handoff_is_accepted_for_a_gap_target(self):
        self.assertEqual(
            [], self.contract.validate_handoff(self.valid_handoff(), self.root)
        )

    def test_handoff_mutations_are_rejected(self):
        test = self.valid_handoff()["models"][0]["rows"][0]["evidence"][0]
        mutations = [
            ("wrong ticket", lambda p: p.__setitem__("ticket", "#999")),
            ("matrix ticket is not a model handoff ticket", lambda p: p.__setitem__("ticket", "#431")),
            ("bad contract sha", lambda p: p.__setitem__("contractSha", "short")),
            ("unknown model", lambda p: p["models"][0].__setitem__("code", "ZZZZZ")),
            ("unknown row", lambda p: p["models"][0]["rows"][0].__setitem__("operation", "write-settings")),
            ("wrong call site", lambda p: p["models"][0]["rows"][0].__setitem__("callSite", "notification")),
            ("deceptive test", lambda p: p["models"][0]["rows"][0].__setitem__("evidence", ["test:docs/development.md::Android"])),
            ("source-only evidence", lambda p: p["models"][0]["rows"][0].__setitem__("evidence", ["source:lib/src/api/settings.rs::is_writable"])),
            ("empty evidence", lambda p: p["models"][0]["rows"][0].__setitem__("evidence", [])),
            ("bad cap evidence", lambda p: p["models"][0]["capabilityGaps"][0].__setitem__("evidence", ["test:scripts/tests/test_model_parity_android.py::ValidDocumentTest.test_document_is_structurally_valid"])),
            ("unknown capability gap", lambda p: p["models"][0]["capabilityGaps"][0].__setitem__("capability", "notACapability")),
            ("unknown fixture", lambda p: p.__setitem__("fixtures", ["missing.fixture"])),
            ("duplicate model", lambda p: p["models"].append(copy.deepcopy(p["models"][0]))),
            ("duplicate row", lambda p: p["models"][0]["rows"].append(copy.deepcopy(p["models"][0]["rows"][0]))),
            ("duplicate capabilityGap", lambda p: p["models"][0]["capabilityGaps"].append(copy.deepcopy(p["models"][0]["capabilityGaps"][0]))),
            ("wrong row transition status", lambda p: p["models"][0]["rows"][0].__setitem__("status", "gap")),
            ("wrong capabilityGap transition status", lambda p: p["models"][0]["capabilityGaps"][0].__setitem__("status", "gap")),
            ("model code is a list", lambda p: p["models"][0].__setitem__("code", [])),
            ("row operation is a list", lambda p: p["models"][0]["rows"][0].__setitem__("operation", [])),
            ("row call site is a dict", lambda p: p["models"][0]["rows"][0].__setitem__("callSite", {})),
            ("capability is a list", lambda p: p["models"][0]["capabilityGaps"][0].__setitem__("capability", [])),
            ("models is a dict", lambda p: p.__setitem__("models", {})),
            ("contractSha is a list", lambda p: p.__setitem__("contractSha", [])),
            ("evidence contains a list", lambda p: p["models"][0]["rows"][0].__setitem__("evidence", [[test]])),
        ]
        for name, mutate in mutations:
            with self.subTest(mutation=name):
                payload = copy.deepcopy(self.valid_handoff())
                mutate(payload)
                try:
                    errors = self.contract.validate_handoff(payload, self.root)
                except (TypeError, KeyError, AttributeError) as error:
                    self.fail(f"{name} raised {type(error).__name__}: {error}")
                self.assertIsInstance(errors, list)
                self.assertNotEqual([], errors, name)

    def test_reapplying_already_closed_or_resolved_targets_is_rejected(self):
        # A3004's read row is already verified and its serialNumber gap resolved
        # in the baseline, so a handoff carrying it is a duplicate application.
        test = self.valid_handoff()["models"][0]["rows"][0]["evidence"][0]
        payload = {
            "ticket": "#467",
            "contractSha": "a" * 40,
            "models": [
                {
                    "code": "A3004",
                    "rows": [
                        {
                            "operation": "read-settings",
                            "callSite": "device-settings-read",
                            "status": "verified",
                            "evidence": [test],
                        }
                    ],
                    "capabilityGaps": [
                        {
                            "capability": "serialNumber",
                            "status": "resolved",
                            "evidence": [test],
                        }
                    ],
                }
            ],
            "fixtures": [],
        }
        errors = self.contract.validate_handoff(payload, self.root)
        self.assertTrue(
            any(
                "already" in error
                and "read-settings" in error
                and "re-application rejected" in error
                for error in errors
            ),
            errors,
        )
        self.assertTrue(
            any(
                "already" in error
                and "serialNumber" in error
                and "re-application rejected" in error
                for error in errors
            ),
            errors,
        )

    def test_handoff_structural_top_level_types_are_errors(self):
        for payload in (
            [],
            {"ticket": [], "contractSha": [], "models": [], "fixtures": []},
            {
                "ticket": "#466",
                "contractSha": "a" * 40,
                "models": [
                    {
                        "code": [],
                        "rows": [{"operation": [], "callSite": [], "status": "verified", "evidence": []}],
                        "capabilityGaps": [{"capability": [], "status": "resolved", "evidence": []}],
                    }
                ],
                "fixtures": [],
            },
        ):
            with self.subTest(payload=str(payload)[:60]):
                try:
                    errors = self.contract.validate_handoff(payload, self.root)
                except (TypeError, KeyError, AttributeError) as error:
                    self.fail(f"validate_handoff raised {type(error).__name__}: {error}")
                self.assertIsInstance(errors, list)
                self.assertNotEqual([], errors)


class InvalidDocumentTest(unittest.TestCase):
    def setUp(self):
        self.gate = load_gate()
        self.gate.data = copy.deepcopy(self.gate.data)

    def errors(self):
        return "\n".join(self.gate.validate())

    # -- completeness ---------------------------------------------------

    def test_removed_model_is_reported(self):
        self.gate.data["models"].pop()
        errors = self.errors()
        self.assertIn("models missing from the Android matrix", errors)
        self.assertIn("the Android matrix has 39 models", errors)

    def test_duplicate_model_is_reported(self):
        model = _model(self.gate.data, "A3004")
        self.gate.data["models"].append(copy.deepcopy(model))
        self.assertIn("duplicate model codes", self.errors())

    def test_removed_capability_is_reported(self):
        model = _model(self.gate.data, "A3004")
        capability = "batteryLevel"
        for row in model["rows"]:
            if capability in row["capabilities"]:
                row["capabilities"].remove(capability)
        errors = self.errors()
        self.assertIn("A3004/read-settings: missing capabilities required for this operation", errors)
        self.assertIn(
            "A3004/read-settings-notification: missing capabilities required for this operation",
            errors,
        )
        self.assertIn(
            "A3004/read-settings-widget: missing capabilities required for this operation",
            errors,
        )
        self.assertIn(capability, errors)

    def test_removed_row_is_reported(self):
        model = _model(self.gate.data, "A3004")
        row = _row(model, "write-settings", "device-settings-write")
        model["rows"].remove(row)
        errors = self.errors()
        self.assertIn("A3004: missing required model operation(s): write-settings", errors)

    def test_removed_read_row_is_reported(self):
        model = _model(self.gate.data, "A3004")
        row = _row(model, "read-settings", "device-settings-read")
        model["rows"].remove(row)
        errors = self.errors()
        self.assertIn("A3004: missing required model operation(s): read-settings", errors)

    def test_removed_notification_row_is_reported(self):
        model = _model(self.gate.data, "A3949")
        row = _row(model, "read-settings-notification", "notification")
        model["rows"].remove(row)
        errors = self.errors()
        self.assertIn(
            "A3949: missing required model operation(s): read-settings-notification", errors
        )

    def test_removed_widget_row_is_reported(self):
        model = _model(self.gate.data, "A3949")
        row = _row(model, "read-settings-widget", "widget")
        model["rows"].remove(row)
        errors = self.errors()
        self.assertIn("A3949: missing required model operation(s): read-settings-widget", errors)

    def test_information_capability_in_write_settings_is_reported(self):
        model = _model(self.gate.data, "A3004")
        write = _row(model, "write-settings", "device-settings-write")
        write["capabilities"].append("batteryLevel")
        errors = self.errors()
        self.assertIn(
            "A3004/write-settings: capabilities outside this operation's membership: batteryLevel",
            errors,
        )

    def test_write_settings_cannot_drop_a_control(self):
        model = _model(self.gate.data, "A3954")
        write = _row(model, "write-settings", "device-settings-write")
        write["capabilities"].remove("ldac")
        errors = self.errors()
        self.assertIn(
            "A3954/write-settings: missing capabilities required for this operation: ldac",
            errors,
        )

    def test_wrong_call_site_for_a_model_operation_is_reported(self):
        model = _model(self.gate.data, "A3004")
        row = _row(model, "read-settings-notification", "notification")
        row["callSite"] = "device-settings-read"
        errors = self.errors()
        self.assertIn(
            "A3004/read-settings-notification: call site must be 'notification'", errors
        )

    def test_capability_unknown_to_the_registry_is_reported(self):
        model = _model(self.gate.data, "A3004")
        model["rows"][0]["capabilities"].append("notARealSetting")
        errors = self.errors()
        self.assertIn("notARealSetting", errors)
        self.assertIn("is not in A3004's demoSettings", errors)

    def test_removed_shared_capability_gap_is_reported(self):
        model = _model(self.gate.data, "A3004")
        self.assertTrue(model["capabilityGaps"])
        removed = model["capabilityGaps"].pop(0)
        errors = self.errors()
        self.assertIn("shared-surface capability gap(s) missing from capabilityGaps", errors)
        self.assertIn(removed["capability"], errors)

    def test_capability_gap_without_registry_backing_is_reported(self):
        model = _model(self.gate.data, "A3004")
        model["capabilityGaps"].append(
            {"capability": "batteryLevel", "ticket": "#421", "reason": "test"}
        )
        self.assertIn("capabilityGaps not backed by", self.errors())

    def test_capability_gap_shared_exception_drift_is_reported(self):
        model = _model(self.gate.data, "A3004")
        entry = model["capabilityGaps"][0]
        entry["sharedExceptions"] = ["EXC-999"]
        self.assertIn("sharedExceptions diverge", self.errors())

    def test_capability_gap_status_must_be_known(self):
        entry = _model(self.gate.data, "A3004")["capabilityGaps"][0]
        entry["status"] = "done"
        self.assertIn("status must be 'gap' or 'resolved'", self.errors())

    def test_resolved_capability_gap_needs_test_evidence(self):
        entry = _model(self.gate.data, "A3004")["capabilityGaps"][0]
        entry["status"] = "resolved"
        entry.pop("evidence", None)
        self.assertIn("resolved capabilityGap needs evidence", self.errors())
        entry["evidence"] = ["source:lib/src/api/settings.rs::is_writable"]
        self.assertIn(
            "resolved capabilityGap needs test: or run: evidence", self.errors()
        )
        entry["evidence"] = [
            "test:android/app/src/test/java/io/github/sckrat/openscl4/features/modular/"
            "ModularSettingsWriterTest.kt::writeSettingUsesTheDisplayedSessionTokenAndSnapshotRevisionAndWaitsForItsTypedResult"
        ]
        self.assertEqual([], self.gate.validate())

    def test_open_capability_gap_with_evidence_is_reported(self):
        entry = _model(self.gate.data, "A3004")["capabilityGaps"][0]
        entry["status"] = "gap"
        entry["evidence"] = ["source:lib/src/api/settings.rs::is_writable"]
        self.assertIn("gap capabilityGap must not claim evidence", self.errors())

    # -- keys -----------------------------------------------------------

    def test_duplicate_key_is_reported(self):
        model = _model(self.gate.data, "A3004")
        row = copy.deepcopy(_row(model, "read-settings", "device-settings-read"))
        model["rows"].append(row)
        errors = self.errors()
        self.assertIn("duplicate key (model, operation, call site)", errors)

    def test_duplicate_application_row_is_reported(self):
        row = copy.deepcopy(self.gate.data["application"][0])
        self.gate.data["application"].append(row)
        self.assertIn("duplicate key (operation, call site)", self.errors())

    def test_unknown_operation_and_call_site_are_reported(self):
        model = _model(self.gate.data, "A3004")
        model["rows"][0]["operation"] = "teleport"
        model["rows"][0]["callSite"] = "nowhere"
        errors = self.errors()
        self.assertIn("unknown operation", errors)
        self.assertIn("unknown call site", errors)

    def test_unknown_row_field_is_reported(self):
        model = _model(self.gate.data, "A3004")
        model["rows"][0]["surprise"] = True
        self.assertIn("unexpected row field", self.errors())

    def test_mac_literal_in_a_row_is_reported(self):
        model = _model(self.gate.data, "A3936")
        row = _row(model, "read-settings", "device-settings-read")
        row["values"] += " [00:11:22:33:44:55]"
        errors = self.errors()
        self.assertIn("MAC-like literal found in the inventory", errors)
        self.assertNotIn("00:11:22:33:44:55", errors)

    def test_application_inventory_deletion_and_addition_are_reported(self):
        removed = self.gate.data["application"].pop()
        errors = self.errors()
        self.assertIn("application inventory is missing", errors)
        self.assertIn(removed["operation"], errors)

        self.setUp()
        extra = copy.deepcopy(self.gate.data["application"][0])
        extra["operation"] = "quick-preset.unknown"
        self.gate.data["application"].append(extra)
        errors = self.errors()
        self.assertIn("unexpected application rows", errors)

    # -- evidence and status -------------------------------------------

    def reopen(self, row):
        row["status"] = "gap"
        row.pop("evidence", None)
        row["gap"] = {"ticket": "#431", "reason": "a test-only tracked gap"}
        return row

    def test_gap_without_ticket_or_reason_is_reported(self):
        model = _model(self.gate.data, "A3004")
        row = self.reopen(_row(model, "read-settings", "device-settings-read"))
        row["gap"].pop("ticket")
        row["gap"]["reason"] = " "
        errors = self.errors()
        self.assertIn("gap needs a ticket", errors)
        self.assertIn("gap needs a reason", errors)

    def test_gap_with_unknown_ticket_is_reported(self):
        model = _model(self.gate.data, "A3004")
        row = self.reopen(_row(model, "read-settings", "device-settings-read"))
        row["gap"]["ticket"] = "#999"
        self.assertIn("is not declared in tickets", self.errors())

    def test_verified_without_evidence_is_reported(self):
        model = _model(self.gate.data, "A3004")
        row = _row(model, "read-settings", "device-settings-read")
        row.pop("gap", None)
        row["status"] = "verified"
        row.pop("evidence", None)
        errors = self.errors()
        self.assertIn("verified needs evidence", errors)

    def test_verified_with_only_source_evidence_is_reported(self):
        model = _model(self.gate.data, "A3004")
        row = _row(model, "read-settings", "device-settings-read")
        row.pop("gap", None)
        row["status"] = "verified"
        row["evidence"] = ["source:lib/src/api/settings.rs::is_writable"]
        self.assertIn("verified needs test: or run: evidence", self.errors())

    def test_missing_legacy_evidence_is_reported(self):
        model = _model(self.gate.data, "A3004")
        _row(model, "read-settings", "device-settings-read")["legacy"] = []
        self.assertIn("legacy must be a non-empty list", self.errors())

    def test_legacy_sha_must_equal_the_source_revision(self):
        model = _model(self.gate.data, "A3004")
        _row(model, "read-settings", "device-settings-read")["legacySha"] = "0" * 40
        self.assertIn("legacySha must equal sourceRevision", self.errors())

    def test_nonexistent_evidence_path_is_reported(self):
        model = _model(self.gate.data, "A3004")
        row = _row(model, "read-settings", "device-settings-read")
        row["legacy"] = ["source:docs/does-not-exist.md"]
        self.assertIn("does not exist", self.errors())

    def test_missing_evidence_anchor_is_reported(self):
        model = _model(self.gate.data, "A3004")
        row = _row(model, "read-settings", "device-settings-read")
        row["legacy"] = ["source:lib/src/api/settings.rs::definitelyNotAFunction"]
        self.assertIn("does not contain", self.errors())

    def test_bad_matrix_anchor_is_reported(self):
        model = _model(self.gate.data, "A3004")
        row = _row(model, "read-settings", "device-settings-read")
        row["legacy"] = [
            "matrix:docs/model-parity-1.2.json#A3004/demoSettings/noSuchGroup"
        ]
        errors = self.errors()
        self.assertIn("needs demoSettings/<group>", errors)

    def test_bad_matrix_model_is_reported(self):
        model = _model(self.gate.data, "A3004")
        row = _row(model, "read-settings", "device-settings-read")
        row["legacy"] = ["matrix:docs/model-parity-1.2.json#ZZZZZ/demoSettings/information"]
        self.assertIn("unknown model ZZZZZ", self.errors())

    def test_run_evidence_must_be_a_run_log(self):
        model = _model(self.gate.data, "A3004")
        row = _row(model, "read-settings", "device-settings-read")
        row.pop("gap", None)
        row["status"] = "verified"
        row["evidence"] = ["run:docs/development.md::PASS anything"]
        self.assertIn("committed run log", self.errors())

    def test_run_evidence_needs_a_log_line(self):
        model = _model(self.gate.data, "A3004")
        row = _row(model, "read-settings", "device-settings-read")
        row.pop("gap", None)
        row["status"] = "verified"
        row["evidence"] = ["run:docs/evidence/304-app-check-en-checks.txt"]
        self.assertIn("PASS/FAIL log line", self.errors())

    def test_unknown_row_with_evidence_is_reported(self):
        model = _model(self.gate.data, "A3004")
        row = _row(model, "read-settings", "device-settings-read")
        row.pop("gap", None)
        row["status"] = "unknown"
        row["evidence"] = ["source:lib/src/api/settings.rs::is_writable"]
        self.assertIn("unknown must not claim evidence", self.errors())

    # -- exceptions -----------------------------------------------------

    def test_undeclared_exception_is_reported(self):
        model = _model(self.gate.data, "A3004")
        row = _row(model, "read-settings", "device-settings-read")
        row.pop("gap", None)
        row["status"] = "exception"
        row["exception"] = "AEXC-999"
        row["evidence"] = ["source:lib/src/api/settings.rs::is_writable"]
        errors = self.errors()
        self.assertIn("AEXC-999", errors)
        self.assertIn("is not declared", errors)

    def test_desktop_exception_id_is_rejected(self):
        model = _model(self.gate.data, "A3004")
        row = _row(model, "read-settings", "device-settings-read")
        row.pop("gap", None)
        row["status"] = "exception"
        row["exception"] = "EXC-001"
        row["evidence"] = ["source:lib/src/api/settings.rs::is_writable"]
        self.assertIn("exception needs an AEXC-NNN id", self.errors())

    def test_exception_outside_its_model_scope_is_reported(self):
        valid_exception_for(self.gate, code="A3004")
        self.gate.exceptions[0]["models"] = "A3005"
        errors = self.errors()
        self.assertIn("does not cover this model", errors)
        self.assertIn("declares model(s) no row uses: A3005", errors)

    def test_exception_outside_its_operation_and_call_site_scope_is_reported(self):
        valid_exception_for(self.gate, code="A3004")
        self.gate.exceptions[0]["operations"] = "read-settings"
        self.gate.exceptions[0]["call_sites"] = "notification"
        errors = self.errors()
        self.assertIn("does not cover operation", errors)
        self.assertIn("does not cover call site", errors)

    def test_exception_outside_its_capability_scope_is_reported(self):
        valid_exception_for(self.gate, code="A3004")
        self.gate.exceptions[0]["capabilities"] = "batteryLevel"
        errors = self.errors()
        self.assertIn("does not cover capability", errors)

    def test_unused_exception_is_reported(self):
        self.gate.exceptions = [
            {
                "id": "AEXC-099",
                "models": "all",
                "capabilities": "all",
                "operations": "all",
                "call_sites": "all",
                "decision": "Owner decision in #421.",
                "reason": "a test-only unused exception",
                "evidence": "source:lib/src/api/settings.rs::is_writable",
            }
        ]
        self.assertIn("is declared but never used", self.errors())

    def test_exception_id_on_a_non_exception_row_is_reported(self):
        model = _model(self.gate.data, "A3004")
        _row(model, "write-settings", "device-settings-write")["exception"] = "AEXC-001"
        self.assertIn("exception is only valid with status exception", self.errors())

    def test_exception_without_owner_decision_is_reported(self):
        valid_exception_for(self.gate, code="A3004")
        self.gate.exceptions[0]["decision"] = ""
        self.assertIn("decision must name an owner decision OD-NNN", self.errors())

    def test_exception_decision_without_a_reference_is_reported(self):
        valid_exception_for(self.gate, code="A3004")
        self.gate.exceptions[0]["decision"] = "#421"
        self.assertIn("decision must name an owner decision OD-NNN", self.errors())

    def test_exception_with_unknown_owner_decision_is_reported(self):
        valid_exception_for(self.gate, code="A3004")
        self.gate.exceptions[0]["decision"] = "OD-999"
        self.assertIn("owner decision OD-999 is not declared in ownerDecisions", self.errors())

    def test_owner_decision_needs_owner_date_reference_and_summary(self):
        valid_exception_for(self.gate, code="A3004")
        decision = self.gate.data["ownerDecisions"]["OD-001"]
        decision["owner"] = " "
        self.assertIn("OD-001: owner is required", self.errors())
        decision["owner"] = "SckraT"
        decision["decidedAt"] = "2026/12/15"
        self.assertIn("OD-001: decidedAt must be YYYY-MM-DD", self.errors())
        decision["decidedAt"] = "2026-12-15"
        decision["reference"] = "https://github.com/SckraT/OpenSCL4/issues/421"
        self.assertIn("OD-001: reference must be a GitHub issue/pull comment link", self.errors())
        decision["reference"] = (
            "https://github.com/SckraT/OpenSCL4/issues/421#issuecomment-123456"
        )
        decision["summary"] = " "
        self.assertIn("OD-001: summary is required", self.errors())

    def test_unused_owner_decision_is_reported(self):
        valid_exception_for(self.gate, code="A3004")
        self.gate.data["ownerDecisions"]["OD-097"] = {
            "owner": "SckraT",
            "decidedAt": "2026-12-15",
            "reference": "https://github.com/SckraT/OpenSCL4/issues/421#issuecomment-123457",
            "summary": "A test-only unused owner decision.",
        }
        self.assertIn("owner decision OD-097 is not used by any exception", self.errors())

    def test_exception_without_evidence_is_reported(self):
        valid_exception_for(self.gate, code="A3004")
        self.gate.exceptions[0]["evidence"] = ""
        self.assertIn("AEXC-099: evidence is required", self.errors())

    def test_exception_without_reason_is_reported(self):
        valid_exception_for(self.gate, code="A3004")
        self.gate.exceptions[0]["reason"] = " "
        self.assertIn("AEXC-099: a reason is required", self.errors())

    def test_duplicate_exception_id_is_reported(self):
        valid_exception_for(self.gate, code="A3004")
        self.gate.exceptions.append(copy.deepcopy(self.gate.exceptions[0]))
        self.assertIn("duplicate exception AEXC-099", self.errors())

    # -- capability-level exceptions -------------------------------------

    def test_capability_exception_outside_its_capability_scope_is_reported(self):
        row = _row(
            _model(self.gate.data, "A3004"), "read-settings", "device-settings-read"
        )
        row["capabilityExceptions"]["batteryLevel"] = "AEXC-001"
        errors = self.errors()
        self.assertIn("does not cover capability batteryLevel", errors)

    def test_capability_exception_names_a_capability_outside_the_row_is_reported(self):
        row = _row(
            _model(self.gate.data, "A3004"), "read-settings", "device-settings-read"
        )
        row["capabilityExceptions"]["noSuchSetting"] = "AEXC-001"
        errors = self.errors()
        self.assertIn("capabilityExceptions names 'noSuchSetting' outside the row capabilities", errors)

    def test_capability_exception_with_an_undeclared_id_is_reported(self):
        row = _row(
            _model(self.gate.data, "A3004"), "read-settings", "device-settings-read"
        )
        row["capabilityExceptions"]["serialNumber"] = "AEXC-999"
        errors = self.errors()
        self.assertIn("AEXC-999 is not declared", errors)

    def test_capability_exception_on_an_unknown_row_is_reported(self):
        row = _row(
            _model(self.gate.data, "A3004"), "read-settings", "device-settings-read"
        )
        row["status"] = "unknown"
        row["evidence"] = []
        errors = self.errors()
        self.assertIn("capabilityExceptions is only valid on verified or gap rows", errors)

    def test_capability_exception_cannot_be_combined_with_a_row_exception(self):
        row = _row(
            _model(self.gate.data, "A3004"), "read-settings", "device-settings-read"
        )
        row["status"] = "exception"
        row["exception"] = "AEXC-001"
        errors = self.errors()
        self.assertIn("capabilityExceptions cannot be combined with a row exception", errors)

    def test_verified_row_with_capability_exception_still_needs_test_evidence(self):
        row = _row(
            _model(self.gate.data, "A3004"), "read-settings", "device-settings-read"
        )
        self.assertIn("serialNumber", row["capabilityExceptions"])
        row["evidence"] = ["source:lib/src/api/settings.rs::is_writable"]
        errors = self.errors()
        self.assertIn("verified needs test: or run: evidence", errors)

    def test_application_row_cannot_carry_capability_exception(self):
        self.gate.data["application"][0]["capabilityExceptions"] = {"serialNumber": "AEXC-001"}
        errors = self.errors()
        self.assertIn("unexpected row field(s) ['capabilityExceptions']", errors)

    def test_capability_exception_capability_scope_drift_is_reported(self):
        rule = next(exception for exception in self.gate.exceptions if exception["id"] == "AEXC-001")
        rule["capabilities"] = "serialNumber"
        errors = self.errors()
        self.assertIn("does not cover capability caseSerialNumber", errors)

    def test_capability_exception_operation_scope_drift_is_reported(self):
        rule = next(exception for exception in self.gate.exceptions if exception["id"] == "AEXC-001")
        rule["operations"] = "read-settings"
        errors = self.errors()
        self.assertIn("does not cover operation read-settings-notification", errors)

    def test_capability_exception_call_site_scope_drift_is_reported(self):
        rule = next(exception for exception in self.gate.exceptions if exception["id"] == "AEXC-001")
        rule["call_sites"] = "device-settings-read"
        errors = self.errors()
        self.assertIn("does not cover call site notification", errors)

    def test_owner_rejected_gap_must_not_be_a_capability_exception(self):
        model = _model(self.gate.data, "A3931")
        row = _row(model, "read-settings", "device-settings-read")
        before_status = row["status"]
        row["capabilityExceptions"]["leftDoublePress"] = "AEXC-001"
        errors = self.errors()
        self.assertIn("does not cover capability leftDoublePress", errors)
        self.assertEqual(before_status, row["status"])

    # -- header / policy ------------------------------------------------

    def test_bad_schema_version_is_reported(self):
        self.gate.data["schemaVersion"] = 99
        self.assertIn("schemaVersion must be 1", self.errors())

    def test_bad_source_revision_is_reported(self):
        self.gate.data["sourceRevision"] = "not-a-sha"
        self.assertIn("sourceRevision must be a 40-character", self.errors())

    def test_bad_gate_policy_is_reported(self):
        self.gate.data["gatePolicy"]["a0"]["blocking"] = []
        self.assertIn("gatePolicy.a0 must be", self.errors())

    def test_registry_path_mismatch_is_reported(self):
        self.gate.data["registry"] = "docs/other.json"
        self.assertIn("registry must be", self.errors())

    def test_missing_ticket_title_is_reported(self):
        self.gate.data["tickets"]["#424"] = " "
        self.assertIn("ticket '#424' needs a non-empty title", self.errors())

    def test_operation_kind_drift_is_reported(self):
        operation = next(
            operation
            for operation in self.gate.data["operations"]
            if operation["id"] == "read-settings"
        )
        operation["kind"] = "write"
        self.assertIn("kind must be", self.errors())

    def test_call_site_ref_must_resolve(self):
        call_site = self.gate.data["callSites"][0]
        call_site["ref"] = "source:docs/does-not-exist.md"
        self.assertIn("does not exist", self.errors())

    def test_null_capabilities_are_a_structural_error_not_a_traceback(self):
        model = _model(self.gate.data, "A3004")
        model["rows"][0]["capabilities"] = None
        errors = self.errors()
        self.assertIn("capabilities must be a non-empty list", errors)

    def test_application_string_is_a_structural_error_not_a_traceback(self):
        self.gate.data["application"] = "x"
        errors = self.errors()
        self.assertIn("application must be a non-empty list", errors)
        self.assertIn("malformed document", errors)


class TestEvidenceReferenceTest(unittest.TestCase):
    """`test:` references must resolve to executable test definitions (#421)."""

    def test_historical_source_cannot_validate_a_live_android_row(self):
        gate = load_gate()
        reference = "source:lib/src/devices/device_model.rs::pub async fn demo_device_registry"
        self.assertIsNotNone(gate._resolve_reference(reference))
        self.assertIsNone(gate._resolve_baseline_reference(reference))

    def test_renamed_test_invalidates_a_previous_lookup(self):
        with tempfile.TemporaryDirectory() as directory:
            gate = load_gate()
            gate.root = Path(directory)
            path = gate.root / "android/app/src/test/java/FixtureTest.kt"
            path.parent.mkdir(parents=True)
            reference = "test:android/app/src/test/java/FixtureTest.kt::correct"
            path.write_text("@Test fun correct() {}", encoding="utf-8")
            self.assertIsNone(gate._resolve_reference(reference))
            path.write_text("@Test fun renamed() {}", encoding="utf-8")
            self.assertIsNotNone(gate._resolve_reference(reference))

    def test_commented_source_and_partial_log_line_are_not_live_evidence(self):
        with tempfile.TemporaryDirectory() as directory:
            gate = load_gate()
            gate.root = Path(directory)
            path = gate.root / "old.kt"
            anchor = "source:old.kt::class LegacyProfileMigration"
            path.write_text("// class LegacyProfileMigration\n", encoding="utf-8")
            self.assertIsNotNone(gate._resolve_reference(anchor))
            path.write_text("fun parseProfilesRenamed() = modularService.writeSettingOther()", encoding="utf-8")
            for stale in ("parseProfiles", "modularService.writeSetting"):
                self.assertIsNotNone(gate._resolve_reference("source:old.kt::" + stale))
            path.write_text("class LegacyProfileMigrationRenamed\n", encoding="utf-8")
            self.assertIsNotNone(gate._resolve_reference(anchor))
            path.write_text("class LegacyProfileMigration\n", encoding="utf-8")
            self.assertIsNone(gate._resolve_reference(anchor))
            log = gate.root / "docs/evidence/example-checks.txt"
            log.parent.mkdir(parents=True)
            log.write_text("FAIL previous result was PASS example\n", encoding="utf-8")
            self.assertIsNotNone(gate._resolve_reference("run:docs/evidence/example-checks.txt::PASS example"))

    def setUp(self):
        self.gate = load_gate()

    def test_every_valid_matrix_test_reference_resolves_to_a_definition(self):
        references = []

        def collect(value):
            if isinstance(value, dict):
                for key, item in value.items():
                    if key == "evidence" and isinstance(item, list):
                        references.extend(
                            reference
                            for reference in item
                            if isinstance(reference, str)
                            and reference.startswith("test:")
                        )
                    else:
                        collect(item)
            elif isinstance(value, list):
                for item in value:
                    collect(item)

        collect(self.gate.data)
        for exception in self.gate.exceptions:
            references.extend(
                reference.strip()
                for reference in str(exception.get("evidence", "")).split(";")
                if reference.strip().startswith("test:")
            )
        self.assertGreaterEqual(len(set(references)), 82)
        for reference in sorted(set(references)):
            with self.subTest(reference=reference):
                self.assertIsNone(self.gate._resolve_reference(reference))

    def test_document_empty_comment_helper_partial_and_renamed_references_are_rejected(self):
        path = "android/src/modular/parity_tests.rs"
        cases = {
            "test:docs/development.md": "needs an exact test name",
            "test:docs/development.md::Android": "must point at a .rs, .kt or .py test source file",
            f"test:{path}::": "needs an exact test name",
            # The word occurs in a source comment, not in a test declaration.
            f"test:{path}::Android": "is not a declared #[test] function",
            # Ordinary helper functions in a test file are not tests.
            f"test:{path}::snapshot_of": "is not a declared #[test] function",
            f"test:{path}::open_a3954_with_controls": "is not a declared #[test] function",
            # Only a prefix/part of the real test name.
            f"test:{path}::a3954_restored_airplane_and_wind_controls": "is not a declared #[test] function",
            # A renamed test no longer has a declaration under the old name.
            f"test:{path}::missingA6ParityTest": "is not a declared #[test] function",
            f"test:{path}::a3954_four_byte_golden_detects_every_neighbour": "is not a declared #[test] function",
            # A source file whose anchor is not an executable test definition.
            "test:lib/src/api/settings.rs::is_writable": "is not a declared #[test] function",
            # Wrong language/zone: documentation and a source file outside src/test.
            "test:docs/model-parity-android.md::Document": "must point at a .rs, .kt or .py test source file",
        }
        for reference, expected in cases.items():
            with self.subTest(reference=reference):
                error = self.gate._resolve_reference(reference)
                self.assertIsNotNone(error)
                self.assertIn(expected, error)

    def test_valid_rust_kotlin_and_python_definitions_resolve(self):
        for reference in (
            "test:android/src/modular/parity_tests.rs::"
            "a3954_restored_airplane_and_wind_controls_are_confirmed_and_reversible",
            "test:core/crates/session/tests/a3954_parity.rs::"
            "an_airplane_mode_read_back_mismatch_is_typed_and_keeps_the_confirmed_controls",
            "test:android/app/src/test/java/io/github/sckrat/openscl4/ui/"
            "AppRootViewModelTest.kt::removingAnotherSavedDevicePreservesTheActiveConnection",
            "test:scripts/tests/test_model_parity_android.py::"
            "ValidDocumentTest.test_document_is_structurally_valid",
        ):
            with self.subTest(reference=reference):
                self.assertIsNone(self.gate._resolve_reference(reference))

    def test_kotlin_backtick_and_python_top_level_definition_formats(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            kotlin = root / "android/app/src/test/java/example/NamesTest.kt"
            kotlin.parent.mkdir(parents=True)
            kotlin.write_text(
                "\n".join(
                    [
                        "class NamesTest {",
                        "    // @Test fun commentOnly() {}",
                        "    /* @Test fun blockCommentOnly() {} */",
                        "    /* old tests /* temporary */",
                        "    @Test fun nestedCommentOnly() {} */",
                        "    @Test",
                        "    fun `a backtick test name`() {}",
                        "    @Test",
                        "    fun annotatedName() {}",
                        "    @Test @OptIn(Experimental::class)",
                        "    fun annotatedWithOptIn() {}",
                        "    fun helper() {}",
                        "}",
                    ]
                ),
                encoding="utf-8",
            )
            python = root / "scripts/tests/test_example.py"
            python.parent.mkdir(parents=True)
            python.write_text(
                "\n".join(
                    [
                        "# def test_commented_out(): pass",
                        "def test_top_level():",
                        "    pass",
                        "def helper():",
                        "    def test_nested(): pass",
                        "class ExampleTest:",
                        "    def test_method(self):",
                        "        pass",
                        "    def helper_method(self):",
                        "        def test_nested_method(): pass",
                    ]
                ),
                encoding="utf-8",
            )
            main_source = root / "android/app/src/main/java/example/MainTest.kt"
            main_source.parent.mkdir(parents=True)
            main_source.write_text(
                "class MainTest {\n    @Test\n    fun notInATestSourceSet() {}\n}\n",
                encoding="utf-8",
            )
            gate = load_gate()
            gate.root = root
            kotlin_path = "android/app/src/test/java/example/NamesTest.kt"
            self.assertIsNone(gate._resolve_reference(f"test:{kotlin_path}::`a backtick test name`"))
            self.assertIsNone(gate._resolve_reference(f"test:{kotlin_path}::a backtick test name"))
            self.assertIsNone(gate._resolve_reference(f"test:{kotlin_path}::annotatedName"))
            self.assertIsNone(gate._resolve_reference(f"test:{kotlin_path}::annotatedWithOptIn"))
            for bad in (
                "commentOnly", "blockCommentOnly", "nestedCommentOnly",
                "helper", "annotated", "annotatedNameExtra",
            ):
                with self.subTest(kotlin=bad):
                    error = gate._resolve_reference(f"test:{kotlin_path}::{bad}")
                    self.assertIsNotNone(error)
                    self.assertIn("is not a declared @Test Kotlin function", error)
            main_error = gate._resolve_reference(
                "test:android/app/src/main/java/example/MainTest.kt::notInATestSourceSet"
            )
            self.assertIsNotNone(main_error)
            self.assertIn("is not in a kotlin test source set", main_error)
            python_path = "scripts/tests/test_example.py"
            self.assertIsNone(gate._resolve_reference(f"test:{python_path}::test_top_level"))
            self.assertIsNone(gate._resolve_reference(f"test:{python_path}::ExampleTest.test_method"))
            for bad in (
                "helper",
                "test_commented_out",
                "test_nested",
                "ExampleTest.test_nested_method",
                "test_top",
                "ExampleTest.helper_method",
                "ExampleTest.missing",
            ):
                with self.subTest(python=bad):
                    error = gate._resolve_reference(f"test:{python_path}::{bad}")
                    self.assertIsNotNone(error)
                    self.assertIn("test evidence", error)

    def test_capability_and_registry_exceptions_do_not_hide_broken_test_references(self):
        gate = load_gate()
        gate.data = copy.deepcopy(gate.data)
        model = _model(gate.data, "A3004")
        row = next(row for row in model["rows"] if row.get("capabilityExceptions"))
        row["evidence"] = ["test:docs/development.md::Android"]
        errors = "\n".join(gate.validate())
        self.assertIn("test evidence 'docs/development.md' must point at", errors)
        self.assertIn("A3004/read-settings/device-settings-read:", errors)

        gate = load_gate()
        gate.exceptions = copy.deepcopy(gate.exceptions)
        gate.exceptions[0]["evidence"] = "test:docs/development.md::Android"
        errors = "\n".join(gate.validate())
        self.assertIn("AEXC-001: test evidence 'docs/development.md' must point at", errors)


class DriverTest(unittest.TestCase):
    def run_script(self, *arguments):
        return subprocess.run(
            [sys.executable, str(SCRIPT), *arguments],
            cwd=ROOT,
            capture_output=True,
            text=True,
            check=False,
        )

    def test_report_is_advisory_and_shows_the_inventory(self):
        result = self.run_script("--report")
        self.assertEqual(0, result.returncode, result.stderr)
        report = load_gate().report()
        self.assertIn("40 models", result.stdout)
        self.assertIn("1131 capabilities", result.stdout)
        self.assertIn("160 model rows + 34 application rows = 194", result.stdout)
        self.assertIn(
            f"blocking:    A0 {report['blockingA0']}, A6 strict {report['blockingA6']}",
            result.stdout,
        )
        self.assertIn(
            f"82 shared-surface capability gaps ({report['openCapabilityGaps']} open, "
            f"{report['resolvedCapabilityGaps']} resolved)",
            result.stdout,
        )
        self.assertRegex(result.stdout, rf"verified\s+{report['byStatus']['verified']}\b")
        self.assertRegex(result.stdout, rf"gap\s+{report['byStatus']['gap']}\b")
        self.assertRegex(result.stdout, r"exception\s+0\b")
        if report["gaps"]:
            self.assertIn(f"Tracked gaps: {len(report['gaps'])}", result.stdout)
        else:
            self.assertNotIn("Tracked gaps:", result.stdout)
        self.assertIn("Exceptions used:", result.stdout)
        self.assertIn("AEXC-001", result.stdout)
        self.assertIn("123 capability rows", result.stdout)

    def test_a0_check_is_green_on_the_complete_inventory(self):
        result = self.run_script("--check")
        self.assertEqual(0, result.returncode, result.stderr)
        report = load_gate().report()
        self.assertIn("green in A0 mode", result.stdout)
        self.assertIn(
            f"{report['blockingA6']} blocking item(s) remain for A6: "
            f"{report['byStatus']['gap']} row gap(s), "
            f"{report['openCapabilityGaps']} open capabilityGap(s)",
            result.stdout,
        )

    def test_a6_strict_check_reflects_the_current_gaps(self):
        result = self.run_script("--check", "--strict")
        report = load_gate().report()
        if report["blockingA6"] > 0:
            self.assertEqual(1, result.returncode, result.stdout + result.stderr)
            self.assertNotIn("green in A6 strict mode", result.stdout)
            self.assertIn(
                f"{report['blockingA6']} blocking item(s) in A6 strict mode "
                f"({report['byStatus']['gap']} row(s), "
                f"{report['openCapabilityGaps']} open capabilityGap(s))",
                result.stderr,
            )
            for model in load_gate().data["models"]:
                for row in model["rows"]:
                    if row["status"] in ("gap", "unknown"):
                        self.assertIn(
                            f"{model['code']}/{row['operation']}/{row['callSite']}",
                            result.stderr,
                        )
        else:
            self.assertEqual(0, result.returncode, result.stdout + result.stderr)
            self.assertIn("green in A6 strict mode", result.stdout)

    def test_json_report_contains_the_counts(self):
        result = self.run_script("--report", "--json")
        self.assertEqual(0, result.returncode, result.stderr)
        payload = json.loads(result.stdout)
        baseline = load_baseline()
        self.assertEqual(40, payload["models"])
        self.assertEqual(194, payload["rows"])
        self.assertEqual(160, payload["modelRows"])
        self.assertEqual(34, payload["applicationRows"])
        self.assertEqual(82, payload["capabilityGaps"])
        self.assertEqual(1131, payload["coveredCapabilities"])
        self.assertEqual(
            payload["capabilityGaps"],
            payload["openCapabilityGaps"] + payload["resolvedCapabilityGaps"],
        )
        self.assertLessEqual(
            payload["openCapabilityGaps"], baseline["counts"]["capabilityGaps"]["gap"]
        )
        self.assertGreaterEqual(
            payload["resolvedCapabilityGaps"],
            baseline["counts"]["capabilityGaps"]["resolved"],
        )
        self.assertEqual(
            payload["blockingA6"],
            payload["byStatus"]["gap"] + payload["openCapabilityGaps"],
        )
        self.assertEqual(0, payload["blockingA0"])
        self.assertEqual(
            len(payload["gaps"]),
            payload["byStatus"]["gap"] + payload["byStatus"]["unknown"],
        )
        self.assertGreaterEqual(
            payload["byStatus"]["verified"],
            baseline["counts"]["byStatus"]["verified"],
        )
        self.assertLessEqual(
            payload["byStatus"]["gap"], baseline["counts"]["byStatus"]["gap"]
        )
        self.assertEqual(0, payload["byStatus"]["exception"])
        self.assertEqual(123, payload["capabilityExceptions"])
        self.assertEqual({"AEXC-001": 123}, payload["capabilityExceptionsUsed"])

    def make_root(self, directory, mutate=None, corrupt_json=False):
        root = Path(directory)
        for name in ("lib", "android", "core"):
            target = root / name
            try:
                os.symlink(ROOT / name, target, target_is_directory=True)
            except OSError:
                # Windows without Developer Mode: a directory junction needs no
                # special privilege and the same evidence paths resolve.
                subprocess.run(
                    ["cmd", "/c", "mklink", "/J", str(target), str(ROOT / name)],
                    capture_output=True,
                    text=True,
                    check=True,
                )
        docs = root / "docs"
        docs.mkdir()
        # Historical source checks validate the ledger against all its
        # consumers and oracles when lib/src/devices is absent.
        (docs / "history").mkdir()
        for name in (
            "model-parity-provenance.json",
            "model-parity-android-legacy-demo.json",
            "model-parity-android-fixtures.json",
            "model-parity-android-baseline.json",
            "device-development.md",
            "history/upstream.md",
            "model-parity-android.json",
            "model-parity-1.2.json",
            "model-parity-surfaces.json",
            "model-parity-android-exceptions.md",
            "model-parity-android.md",
        ):
            shutil.copyfile(ROOT / "docs" / name, docs / name)
        data_path = docs / "model-parity-android.json"
        if corrupt_json:
            data_path.write_text('{"schemaVersion": 1,', encoding="utf-8")
        elif mutate is not None:
            data = json.loads(data_path.read_text(encoding="utf-8"))
            mutate(data)
            data_path.write_text(json.dumps(data), encoding="utf-8")
        return root

    def test_corrupt_json_exits_two(self):
        with tempfile.TemporaryDirectory() as directory:
            root = self.make_root(directory, corrupt_json=True)
            result = self.run_script("--root", str(root), "--report")
        self.assertEqual(2, result.returncode, result.stdout + result.stderr)
        self.assertIn("not valid JSON", result.stderr)

    def test_structural_error_exits_two_in_both_modes(self):
        def drop_model(data):
            # A3029 shares its historical sources with A3028. Removing the
            # sole consumer of a source would invalidate the ledger first.
            data["models"].remove(_model(data, "A3029"))

        with tempfile.TemporaryDirectory() as directory:
            root = self.make_root(directory, mutate=drop_model)
            for arguments in (("--report",), ("--check",), ("--check", "--strict")):
                result = self.run_script("--root", str(root), *arguments)
                self.assertEqual(2, result.returncode, result.stdout + result.stderr)
                self.assertIn("structural error", result.stderr)
                self.assertIn("models missing from the Android matrix", result.stderr)

    def test_deleted_capability_in_the_file_exits_two(self):
        def drop_capability(data):
            model = next(model for model in data["models"] if model["code"] == "A3954")
            for row in model["rows"]:
                if "ambientSoundMode" in row["capabilities"]:
                    row["capabilities"].remove("ambientSoundMode")

        with tempfile.TemporaryDirectory() as directory:
            root = self.make_root(directory, mutate=drop_capability)
            result = self.run_script("--root", str(root), "--check")
        self.assertEqual(2, result.returncode, result.stdout + result.stderr)
        self.assertIn("ambientSoundMode", result.stderr)
        self.assertIn("missing capabilities required for this operation", result.stderr)

    def test_malformed_shapes_exit_two_without_traceback(self):
        def null_capabilities(data):
            for model in data["models"]:
                if model["code"] == "A3004":
                    model["rows"][0]["capabilities"] = None

        def string_application(data):
            data["application"] = "x"

        for mutate in (null_capabilities, string_application):
            with self.subTest(mutation=mutate.__name__):
                with tempfile.TemporaryDirectory() as directory:
                    root = self.make_root(directory, mutate=mutate)
                    result = self.run_script("--root", str(root), "--check")
                self.assertEqual(2, result.returncode, result.stdout + result.stderr)
                self.assertIn("structural error", result.stderr)
                self.assertNotIn("Traceback", result.stdout + result.stderr)

    def test_a6_strict_copy_rejects_a_removed_row(self):
        def drop_write_row(data):
            model = next(model for model in data["models"] if model["code"] == "A3004")
            model["rows"] = [
                row for row in model["rows"] if row["operation"] != "write-settings"
            ]

        with tempfile.TemporaryDirectory() as directory:
            root = self.make_root(directory, mutate=drop_write_row)
            result = self.run_script("--root", str(root), "--check", "--strict")
        self.assertEqual(2, result.returncode, result.stdout + result.stderr)
        self.assertIn("structural error", result.stderr)
        self.assertIn("A3004: missing required model operation(s): write-settings", result.stderr)

    def test_a6_strict_copy_rejects_a_baseline_source_reused_as_live_evidence(self):
        def use_legacy_source_as_evidence(data):
            row = data["models"][0]["rows"][0]
            historical = next(ref for ref in row["legacy"] if "DeviceSettingsManager.kt" in ref)
            row["evidence"].append(historical)

        with tempfile.TemporaryDirectory() as directory:
            root = self.make_root(directory, mutate=use_legacy_source_as_evidence)
            self.assertFalse((root / ".git").exists())
            result = self.run_script("--root", str(root), "--check", "--strict")
        self.assertEqual(2, result.returncode, result.stdout + result.stderr)
        self.assertIn("DeviceSettingsManager.kt does not exist", result.stderr)

    def test_a6_strict_copy_rejects_a_bad_test_reference(self):
        def break_test_reference(data):
            model = next(model for model in data["models"] if model["code"] == "A3004")
            row = next(row for row in model["rows"] if row["operation"] == "read-settings")
            row["evidence"] = [
                "test:android/src/modular/parity_tests.rs::missingA6ParityTest"
            ]

        with tempfile.TemporaryDirectory() as directory:
            root = self.make_root(directory, mutate=break_test_reference)
            result = self.run_script("--root", str(root), "--check", "--strict")
        self.assertEqual(2, result.returncode, result.stdout + result.stderr)
        self.assertIn("structural error", result.stderr)
        self.assertIn("missingA6ParityTest", result.stderr)
        self.assertIn("is not a declared #[test] function", result.stderr)
        self.assertNotIn("blocking item(s) in A6 strict mode", result.stderr)

    def test_a6_strict_diagnoses_broken_test_references_despite_current_gaps(self):
        # On the untouched copy the strict gate reflects the live matrix: red
        # while gaps remain, green after #471 closes them. A broken reference is
        # always a structural exit 2 diagnosed independently of that state.
        with tempfile.TemporaryDirectory() as directory:
            root = self.make_root(directory)
            baseline = self.run_script("--root", str(root), "--check", "--strict")
            live = android.AndroidGate(root).report()
        if live["blockingA6"] > 0:
            self.assertEqual(1, baseline.returncode, baseline.stdout + baseline.stderr)
            self.assertIn(
                f"{live['blockingA6']} blocking item(s) in A6 strict mode "
                f"({live['byStatus']['gap']} row(s), "
                f"{live['openCapabilityGaps']} open capabilityGap(s))",
                baseline.stderr,
            )
        else:
            self.assertEqual(0, baseline.returncode, baseline.stdout + baseline.stderr)
            self.assertIn("green in A6 strict mode", baseline.stdout)

        examples = [
            ("test:docs/development.md", "needs an exact test name"),
            (
                "test:docs/development.md::Android",
                "must point at a .rs, .kt or .py test source file",
            ),
            ("test:android/src/modular/parity_tests.rs::", "needs an exact test name"),
            (
                "test:android/src/modular/parity_tests.rs::Android",
                "is not a declared #[test] function",
            ),
            (
                "test:android/src/modular/parity_tests.rs::snapshot_of",
                "is not a declared #[test] function",
            ),
            (
                "test:android/src/modular/parity_tests.rs::"
                "a3954_restored_airplane_and_wind_controls",
                "is not a declared #[test] function",
            ),
            (
                "test:android/src/modular/parity_tests.rs::missingA6ParityTest",
                "is not a declared #[test] function",
            ),
            (
                "test:android/src/modular/parity_tests.rs::"
                "a3954_restored_airplane_and_wind_controls_are_confirmed_and_reversible_renamed",
                "is not a declared #[test] function",
            ),
        ]
        for broken, expected in examples:
            with self.subTest(reference=broken):

                def mutate(data, broken=broken):
                    model = _model(data, "A3954")
                    row = next(
                        row for row in model["rows"] if row["operation"] == "write-settings"
                    )
                    row["evidence"] = [broken]

                with tempfile.TemporaryDirectory() as directory:
                    root = self.make_root(directory, mutate=mutate)
                    result = self.run_script("--root", str(root), "--check", "--strict")
                    gate = android.AndroidGate(root)
                    errors = gate.validate()
                    blocking = gate.report()["blockingA6"]
                self.assertEqual(
                    live["blockingA6"],
                    blocking,
                    "the broken reference must not change the gap blocker count",
                )
                self.assertEqual(2, result.returncode, result.stdout + result.stderr)
                self.assertIn("structural error", result.stderr)
                self.assertIn(expected, result.stderr)
                self.assertIn(
                    "A3954/write-settings/device-settings-write: test evidence",
                    result.stderr,
                )
                self.assertNotIn("blocking item(s) in A6 strict mode", result.stderr)
                self.assertTrue(any(expected in error for error in errors), errors)

    def test_a6_strict_copy_rejects_an_unknown_status(self):
        def unknown_status(data):
            model = next(model for model in data["models"] if model["code"] == "A3004")
            row = next(row for row in model["rows"] if row["operation"] == "read-settings")
            row["status"] = "mostly-verified"
            row["evidence"] = []

        with tempfile.TemporaryDirectory() as directory:
            root = self.make_root(directory, mutate=unknown_status)
            result = self.run_script("--root", str(root), "--check", "--strict")
        self.assertEqual(2, result.returncode, result.stdout + result.stderr)
        self.assertIn("status 'mostly-verified' is not in", result.stderr)

    def test_strict_blocks_open_capability_gaps_even_when_rows_are_verified(self):
        def reopen_gaps(data):
            for model in data["models"]:
                for entry in model["capabilityGaps"]:
                    entry["status"] = "gap"
                    entry.pop("evidence", None)

        with tempfile.TemporaryDirectory() as directory:
            root = self.make_root(directory, mutate=reopen_gaps)
            result = self.run_script("--root", str(root), "--check", "--strict")
            live = android.AndroidGate(root).report()
        self.assertEqual(1, result.returncode, result.stdout + result.stderr)
        self.assertIn(
            f"{live['byStatus']['gap']} row(s), 82 open capabilityGap(s)",
            result.stderr,
        )

    def test_strict_copy_reports_the_current_gaps(self):
        with tempfile.TemporaryDirectory() as directory:
            root = self.make_root(directory)
            result = self.run_script("--root", str(root), "--check", "--strict")
            live = android.AndroidGate(root).report()
        if live["blockingA6"] > 0:
            self.assertEqual(1, result.returncode, result.stdout + result.stderr)
            self.assertIn(
                f"{live['blockingA6']} blocking item(s) in A6 strict mode "
                f"({live['byStatus']['gap']} row(s), "
                f"{live['openCapabilityGaps']} open capabilityGap(s))",
                result.stderr,
            )
        else:
            self.assertEqual(0, result.returncode, result.stdout + result.stderr)
            self.assertIn("green in A6 strict mode", result.stdout)


class AndroidWorkflowTest(unittest.TestCase):
    def test_android_workflow_requires_the_strict_gate_and_native_script_tests(self):
        text = (ROOT / ".github/workflows/test-android.yml").read_text(encoding="utf-8")
        self.assertIn("scripts/model_parity_android.py --check --strict", text)
        self.assertIn("scripts/model_parity_android.py --check", text)
        self.assertIn("scripts/model_parity_surfaces.py --check", text)
        self.assertIn("python3 -m unittest discover -s scripts/tests", text)
        self.assertIn("cargo test --locked -p openscl4-android -p openscl4-profiles", text)
        self.assertIn("cargo test --locked -p openscl4-protocol --test conformance", text)
        self.assertIn("scripts/**", text)
        self.assertIn("docs/model-parity-android*.json", text)
        self.assertIn("docs/model-parity-1.2.json", text)

    def test_negative_script_tests_run_even_when_the_strict_gate_is_red(self):
        # The owner-rejected 46 blockers keep `--strict` failing; the Python
        # tests, Rust boundary suite and Gradle tests after it must still run.
        text = (ROOT / ".github/workflows/test-android.yml").read_text(encoding="utf-8")
        strict_at = text.index("python3 scripts/model_parity_android.py --check --strict")
        tests_at = text.index("python3 -m unittest discover -s scripts/tests -v")
        self.assertLess(strict_at, tests_at)
        self.assertIn("if: ${{ !cancelled() }}", text[strict_at:tests_at])
        self.assertGreaterEqual(text.count("if: ${{ !cancelled() }}"), 4)
        self.assertIn("scripts/model_parity_android.py --check --strict", text)


if __name__ == "__main__":
    unittest.main()
