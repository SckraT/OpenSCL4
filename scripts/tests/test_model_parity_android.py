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
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts/model_parity_android.py"
DATA_PATH = ROOT / "docs/model-parity-android.json"
REGISTRY_PATH = ROOT / "docs/model-parity-1.2.json"
SHARED_PATH = ROOT / "docs/model-parity-surfaces.json"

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


def valid_exception_for(gate, code="A3004", operation="read-settings-notification"):
    """Mutate the gate so one row is an owner-approved exception; returns the id."""
    model = _model(gate.data, code)
    row = next(row for row in model["rows"] if row["operation"] == operation)
    row.pop("gap", None)
    row["status"] = "exception"
    row["exception"] = "AEXC-001"
    row["evidence"] = ["source:lib/src/api/device.rs::set_setting_values"]
    gate.exceptions = [
        {
            "id": "AEXC-001",
            "models": code,
            "capabilities": "all",
            "operations": operation,
            "call_sites": row["callSite"],
            "decision": "Owner decision in #421.",
            "reason": "A test-only exception.",
            "evidence": "source:lib/src/api/device.rs::set_setting_values",
        }
    ]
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

    def test_no_desktop_or_cli_exception_is_inherited(self):
        self.assertEqual([], self.gate.exceptions)
        for model in self.gate.data["models"]:
            for row in model["rows"]:
                self.assertNotEqual("exception", row["status"])
                self.assertNotIn("exception", row)
        for row in self.gate.data["application"]:
            self.assertNotEqual("exception", row["status"])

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
        self.assertEqual(87, total)

    def test_application_inventory_is_fixed(self):
        keys = [
            (row["operation"], row["callSite"]) for row in self.gate.data["application"]
        ]
        self.assertEqual(list(android.APPLICATION_ROWS), keys)

    def test_special_models_have_explicit_notes_and_gaps(self):
        for code in ("A3954", "A3062", "A3949", "D1202", "D1202C"):
            with self.subTest(model=code):
                model = _model(self.gate.data, code)
                self.assertTrue(model["notes"])
        a3954 = _model(self.gate.data, "A3954")
        self.assertEqual(
            {
                "airplaneMode",
                "caseSerialNumber",
                "dualConnectionsDevices",
                "serialNumber",
                "windNoiseDetected",
                "windNoiseSuppression",
            },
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
                    self.gate._resolve_reference(call_site["ref"]),
                    call_site["ref"],
                )

    def test_report_totals_are_consistent(self):
        report = self.gate.report()
        self.assertEqual(40, report["models"])
        self.assertEqual(160, report["modelRows"])
        self.assertEqual(31, report["applicationRows"])
        self.assertEqual(191, report["rows"])
        self.assertEqual(1131, report["capabilities"])
        self.assertEqual(1131, report["coveredCapabilities"])
        self.assertEqual(87, report["capabilityGaps"])
        self.assertEqual(
            report["rows"], sum(report["byStatus"].values())
        )
        self.assertEqual(0, report["blockingA0"])
        self.assertEqual(191, report["blockingA6"])
        self.assertEqual(191, len(report["gaps"]))
        self.assertEqual(0, report["byStatus"]["verified"])
        self.assertEqual(0, report["byStatus"]["exception"])

    def test_owner_approved_exception_is_accepted_when_its_scope_matches(self):
        row = valid_exception_for(self.gate)
        self.assertEqual([], self.gate.validate())
        self.assertEqual("exception", row["status"])
        self.assertEqual(["AEXC-001"], list(self.gate.report()["exceptionsUsed"]))


class InvalidDocumentTest(unittest.TestCase):
    def setUp(self):
        self.gate = load_gate()
        self.gate.data = copy.deepcopy(self.gate.data)
        self.gate.exceptions = []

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
        self.assertIn("A3004: capability(ies) from demoSettings not covered", errors)
        self.assertIn(capability, errors)

    def test_removed_row_is_reported(self):
        model = _model(self.gate.data, "A3004")
        row = _row(model, "write-settings", "device-settings-write")
        model["rows"].remove(row)
        errors = self.errors()
        self.assertIn("A3004: control/action capability(ies) not covered by a write-settings row", errors)

    def test_removed_read_row_is_reported(self):
        model = _model(self.gate.data, "A3004")
        row = _row(model, "read-settings", "device-settings-read")
        model["rows"].remove(row)
        errors = self.errors()
        self.assertIn("A3004: capability(ies) from demoSettings not covered by a read-settings row", errors)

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

    def test_gap_without_ticket_or_reason_is_reported(self):
        model = _model(self.gate.data, "A3004")
        row = _row(model, "read-settings", "device-settings-read")
        row["gap"].pop("ticket")
        row["gap"]["reason"] = " "
        errors = self.errors()
        self.assertIn("gap needs a ticket", errors)
        self.assertIn("gap needs a reason", errors)

    def test_gap_with_unknown_ticket_is_reported(self):
        model = _model(self.gate.data, "A3004")
        _row(model, "read-settings", "device-settings-read")["gap"]["ticket"] = "#999"
        self.assertIn("is not declared in tickets", self.errors())

    def test_verified_without_evidence_is_reported(self):
        model = _model(self.gate.data, "A3004")
        row = _row(model, "read-settings", "device-settings-read")
        row.pop("gap")
        row["status"] = "verified"
        row.pop("evidence", None)
        errors = self.errors()
        self.assertIn("verified needs evidence", errors)

    def test_verified_with_only_source_evidence_is_reported(self):
        model = _model(self.gate.data, "A3004")
        row = _row(model, "read-settings", "device-settings-read")
        row.pop("gap")
        row["status"] = "verified"
        row["evidence"] = ["source:lib/src/api/device.rs::set_setting_values"]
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
        row["legacy"] = ["source:lib/src/api/device.rs::definitelyNotAFunction"]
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
        row.pop("gap")
        row["status"] = "verified"
        row["evidence"] = ["run:docs/development.md::PASS anything"]
        self.assertIn("committed run log", self.errors())

    def test_run_evidence_needs_a_log_line(self):
        model = _model(self.gate.data, "A3004")
        row = _row(model, "read-settings", "device-settings-read")
        row.pop("gap")
        row["status"] = "verified"
        row["evidence"] = ["run:docs/evidence/304-app-check-en-checks.txt"]
        self.assertIn("PASS/FAIL log line", self.errors())

    def test_unknown_row_with_evidence_is_reported(self):
        model = _model(self.gate.data, "A3004")
        row = _row(model, "read-settings", "device-settings-read")
        row.pop("gap")
        row["status"] = "unknown"
        row["evidence"] = ["source:lib/src/api/device.rs::set_setting_values"]
        self.assertIn("unknown must not claim evidence", self.errors())

    # -- exceptions -----------------------------------------------------

    def test_undeclared_exception_is_reported(self):
        model = _model(self.gate.data, "A3004")
        row = _row(model, "read-settings", "device-settings-read")
        row.pop("gap")
        row["status"] = "exception"
        row["exception"] = "AEXC-999"
        row["evidence"] = ["source:lib/src/api/device.rs::set_setting_values"]
        errors = self.errors()
        self.assertIn("AEXC-999", errors)
        self.assertIn("is not declared", errors)

    def test_desktop_exception_id_is_rejected(self):
        model = _model(self.gate.data, "A3004")
        row = _row(model, "read-settings", "device-settings-read")
        row.pop("gap")
        row["status"] = "exception"
        row["exception"] = "EXC-001"
        row["evidence"] = ["source:lib/src/api/device.rs::set_setting_values"]
        self.assertIn("exception needs an AEXC-NNN id", self.errors())

    def test_exception_outside_its_model_scope_is_reported(self):
        valid_exception_for(self.gate, code="A3004")
        self.gate.exceptions[0]["models"] = "A3005"
        errors = self.errors()
        self.assertIn("does not cover this model", errors)
        self.assertIn("declares model(s) no row uses: A3005", errors)

    def test_exception_outside_its_operation_and_call_site_scope_is_reported(self):
        valid_exception_for(self.gate, code="A3004")
        self.gate.exceptions[0]["operations"] = "write-settings"
        self.gate.exceptions[0]["call_sites"] = "device-settings-write"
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
                "evidence": "source:lib/src/api/device.rs::set_setting_values",
            }
        ]
        self.assertIn("is declared but never used", self.errors())

    def test_exception_id_on_a_non_exception_row_is_reported(self):
        model = _model(self.gate.data, "A3004")
        _row(model, "read-settings", "device-settings-read")["exception"] = "AEXC-001"
        self.assertIn("exception is only valid with status exception", self.errors())

    def test_exception_without_owner_decision_is_reported(self):
        valid_exception_for(self.gate, code="A3004")
        self.gate.exceptions[0]["decision"] = ""
        self.assertIn("an owner decision is required", self.errors())

    def test_exception_decision_without_a_reference_is_reported(self):
        valid_exception_for(self.gate, code="A3004")
        self.gate.exceptions[0]["decision"] = "владелец согласен"
        self.assertIn("must link an issue or pull reference", self.errors())

    def test_exception_without_evidence_is_reported(self):
        valid_exception_for(self.gate, code="A3004")
        self.gate.exceptions[0]["evidence"] = ""
        self.assertIn("AEXC-001: evidence is required", self.errors())

    def test_exception_without_reason_is_reported(self):
        valid_exception_for(self.gate, code="A3004")
        self.gate.exceptions[0]["reason"] = " "
        self.assertIn("AEXC-001: a reason is required", self.errors())

    def test_duplicate_exception_id_is_reported(self):
        valid_exception_for(self.gate, code="A3004")
        self.gate.exceptions.append(copy.deepcopy(self.gate.exceptions[0]))
        self.assertIn("duplicate exception AEXC-001", self.errors())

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
        self.assertIn("40 models", result.stdout)
        self.assertIn("1131 capabilities", result.stdout)
        self.assertIn("160 model rows + 31 application rows = 191", result.stdout)
        self.assertIn("blocking:    A0 0, A6 strict 191", result.stdout)
        self.assertIn("Desktop/CLI exceptions are not inherited", result.stdout)

    def test_a0_check_is_green_with_tracked_gaps(self):
        result = self.run_script("--check")
        self.assertEqual(0, result.returncode, result.stderr)
        self.assertIn("green in A0 mode", result.stdout)
        self.assertIn("191 tracked gap(s)", result.stdout)

    def test_a6_strict_check_blocks_gaps(self):
        result = self.run_script("--check", "--strict")
        self.assertEqual(1, result.returncode)
        self.assertIn("191 blocking row(s) in A6 strict mode", result.stderr)
        self.assertIn("#431", result.stderr)

    def test_json_report_contains_the_counts(self):
        result = self.run_script("--report", "--json")
        self.assertEqual(0, result.returncode, result.stderr)
        payload = json.loads(result.stdout)
        self.assertEqual(40, payload["models"])
        self.assertEqual(191, payload["rows"])
        self.assertEqual(160, payload["modelRows"])
        self.assertEqual(31, payload["applicationRows"])
        self.assertEqual(87, payload["capabilityGaps"])
        self.assertEqual(1131, payload["coveredCapabilities"])
        self.assertEqual(191, payload["blockingA6"])
        self.assertEqual(0, payload["blockingA0"])
        self.assertEqual(191, len(payload["gaps"]))

    def make_root(self, directory, mutate=None, corrupt_json=False):
        root = Path(directory)
        for name in ("lib", "android"):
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
        for name in (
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
            data["models"].pop()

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
        self.assertIn("not covered by any row", result.stderr)


if __name__ == "__main__":
    unittest.main()
