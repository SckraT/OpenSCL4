"""Tests for the model parity surface gate (`scripts/model_parity_surfaces.py`).

The gate is only useful if it cannot pass by accident: these tests pin the
schema, the evidence resolution, the matrix cross-check and the two-sided
exception registry (declared vs used, including a stale scope whose declared
models, capabilities or surfaces no row uses), plus the report/check exit codes.
"""

import contextlib
import copy
import importlib.util
import io
import json
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts/model_parity_surfaces.py"
MATRIX_PATH = ROOT / "docs/model-parity-1.2.json"

SPEC = importlib.util.spec_from_file_location("model_parity_surfaces", SCRIPT)
surfaces = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = surfaces
SPEC.loader.exec_module(surfaces)


def load_gate():
    return surfaces.Gate(ROOT)


def model_capabilities(document):
    for model in document["models"]:
        for capability in model["capabilities"]:
            yield model["code"], capability


def cell(capability, surface):
    raw = capability[surface]
    return {"status": raw} if isinstance(raw, str) else raw


class ValidDocumentTest(unittest.TestCase):
    def test_move_requires_live_reference_update_even_when_the_old_name_is_in_a_comment(self):
        with tempfile.TemporaryDirectory() as directory:
            gate = load_gate()
            gate.root = Path(directory)
            source = gate.root / "old.rs"
            source.write_text("#[test]\nfn works() {}\n", encoding="utf-8")
            old = "test:old.rs::works"
            self.assertIsNone(gate._resolve_evidence(old, None, None))
            source.rename(gate.root / "new.rs")
            source.write_text("// fn works() {}\nuse crate::new::works;\n", encoding="utf-8")
            self.assertIsNotNone(gate._resolve_evidence(old, None, None))
            self.assertIsNotNone(gate._resolve_evidence("source:old.rs::works", None, None))
            self.assertIsNone(gate._resolve_evidence("test:new.rs::works", None, None))
            self.assertIsNone(gate._resolve_evidence("source:new.rs::works", None, None))
            self.assertIsNotNone(gate._resolve_evidence("source:new.rs", None, None))
            log = gate.root / "docs/evidence/example-checks.txt"
            log.parent.mkdir(parents=True)
            log.write_text("FAIL last result was PASS example\n", encoding="utf-8")
            self.assertIsNotNone(gate._resolve_evidence("run:docs/evidence/example-checks.txt::PASS example", None, None))
            self.assertIsNotNone(gate._resolve_evidence("source:../new.rs::works", None, None))

    def setUp(self):
        self.gate = load_gate()

    def test_document_is_structurally_valid(self):
        self.assertEqual([], self.gate.validate())

    def test_models_are_the_forty_matrix_codes(self):
        matrix = json.loads(MATRIX_PATH.read_text(encoding="utf-8"))
        matrix_codes = [model["code"] for model in matrix["models"]]
        gate_codes = [model["code"] for model in self.gate.data["models"]]
        self.assertEqual(40, len(gate_codes))
        self.assertEqual(matrix_codes, gate_codes)

    def test_every_surface_is_present_for_every_model_capability(self):
        for code, capability in model_capabilities(self.gate.data):
            for surface in surfaces.SURFACES:
                with self.subTest(model=code, capability=capability["id"], surface=surface):
                    self.assertIn(surface, capability)

    def test_capability_ids_are_unique(self):
        for model in self.gate.data["models"]:
            ids = [capability["id"] for capability in model["capabilities"]]
            self.assertEqual(len(ids), len(set(ids)), model["code"])
        app_ids = [capability["id"] for capability in self.gate.data["application"]]
        self.assertEqual(len(app_ids), len(set(app_ids)))

    def test_verified_and_missing_rows_carry_resolving_evidence(self):
        for code, capability in model_capabilities(self.gate.data):
            for surface in surfaces.SURFACES:
                entry = cell(capability, surface)
                if entry["status"] not in ("verified", "missing"):
                    continue
                with self.subTest(model=code, capability=capability["id"], surface=surface):
                    self.assertTrue(entry["evidence"])
                    for reference in entry["evidence"]:
                        self.assertIsNone(
                            self.gate._resolve_evidence(reference, code, capability["id"]),
                            reference,
                        )

    def test_exception_rows_are_declared_and_scope_checked(self):
        declared = {row["id"]: row for row in self.gate.exceptions}
        used = {}
        for code, capability in model_capabilities(self.gate.data):
            for surface in surfaces.SURFACES:
                entry = cell(capability, surface)
                if entry["status"] != "exception":
                    continue
                self.assertIn(entry["exception"], declared)
                scopes = used.setdefault(
                    entry["exception"],
                    {"models": set(), "capabilities": set(), "surfaces": set()},
                )
                scopes["models"].add(code)
                scopes["capabilities"].add(f"setting:{capability['id']}")
                scopes["surfaces"].add(surface)
        for capability in self.gate.data["application"]:
            for surface in surfaces.APPLICATION_SURFACES:
                entry = cell(capability, surface)
                if entry["status"] != "exception":
                    continue
                self.assertIn(entry["exception"], declared)
                scopes = used.setdefault(
                    entry["exception"],
                    {"models": set(), "capabilities": set(), "surfaces": set()},
                )
                scopes["capabilities"].add(capability["id"])
                scopes["surfaces"].add(surface)
        self.assertEqual(set(used), set(declared), "declared and used exceptions must match")
        for exception_id, row in declared.items():
            for dimension in ("models", "capabilities", "surfaces"):
                declared_values = surfaces.parse_scope(row[dimension])
                if declared_values is None:
                    continue
                with self.subTest(exception=exception_id, dimension=dimension):
                    self.assertEqual(
                        set(),
                        set(declared_values) - used[exception_id][dimension],
                        "every declared scope entry needs at least one exception row",
                    )

    def test_unknown_rows_claim_no_evidence(self):
        for code, capability in model_capabilities(self.gate.data):
            for surface in surfaces.SURFACES:
                entry = cell(capability, surface)
                if entry["status"] != "unknown":
                    continue
                with self.subTest(model=code, capability=capability["id"], surface=surface):
                    self.assertNotIn("evidence", entry)
                    self.assertNotIn("exception", entry)

    def test_matrix_inventory_is_cross_checked(self):
        matrix = json.loads(MATRIX_PATH.read_text(encoding="utf-8"))
        by_code = {model["code"]: model for model in matrix["models"]}
        for model in self.gate.data["models"]:
            matrix_model = by_code[model["code"]]
            expected = [
                (setting, group)
                for group, ids in matrix_model["demoSettings"].items()
                for setting in ids
            ]
            actual = [
                (capability["id"], capability["group"])
                for capability in model["capabilities"]
            ]
            self.assertEqual(expected, actual, model["code"])
            self.assertEqual(
                matrix_model.get("modules", []), model["backend"]["modules"]
            )
            self.assertEqual(
                [entry["operation"] for entry in matrix_model.get("coreCoverage", [])],
                model["backend"]["operations"],
            )
            self.assertEqual(
                matrix_model.get("variants", []), model["backend"]["variants"]
            )

    def test_top_level_references_match_the_constants(self):
        self.assertEqual(surfaces.MATRIX_RELATIVE, self.gate.data["matrix"])
        self.assertEqual(surfaces.EXCEPTIONS_RELATIVE, self.gate.data["exceptions"])
        self.assertEqual(surfaces.GATE_POLICY, self.gate.data["gatePolicy"])
        self.assertEqual(list(surfaces.SURFACES), self.gate.data["surfaces"])

    def test_application_inventory_is_fixed(self):
        ids = [capability["id"] for capability in self.gate.data["application"]]
        self.assertEqual(5, len(ids))
        self.assertEqual(list(surfaces.APPLICATION_CAPABILITIES), ids)

    def test_android_is_explicitly_excluded(self):
        android = self.gate.data["android"]
        self.assertEqual("excluded", android["status"])
        self.assertIn("android", android["reason"].lower())

    def test_gate_is_closed(self):
        report = self.gate.report()
        self.assertEqual(0, len(report["gaps"]), report["gaps"][:5])
        self.assertEqual(0, report["byStatus"]["missing"])
        self.assertEqual(0, report["byStatus"]["unknown"])
        self.assertEqual(
            report["rows"],
            report["byStatus"]["verified"] + report["byStatus"]["exception"],
        )

    def test_report_totals_are_consistent(self):
        report = self.gate.report()
        self.assertEqual(sum(report["byStatus"].values()), report["rows"])
        self.assertEqual(
            report["rows"],
            sum(sum(counts.values()) for counts in report["bySurface"].values()),
        )
        blocking = sum(
            count for status, count in report["byStatus"].items() if status in ("unknown", "missing")
        )
        self.assertEqual(blocking, len(report["gaps"]))


def _model(document, code):
    return next(model for model in document["models"] if model["code"] == code)


class DriverTest(unittest.TestCase):
    """The gate command must be honest: report 0 and check 0 on the closed gate, and the
    check policy still exits 1 while a gap remains."""

    def test_report_and_check_exit_zero_on_the_closed_gate(self):
        report = subprocess.run(
            [sys.executable, str(SCRIPT), "--report"],
            cwd=ROOT,
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(0, report.returncode, report.stderr)
        self.assertIn("Readiness:", report.stdout)
        self.assertIn("3403/3403 = 100.0%", report.stdout)
        self.assertIn("desktop-session", report.stdout)
        check = subprocess.run(
            [sys.executable, str(SCRIPT), "--check"],
            cwd=ROOT,
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(0, check.returncode, check.stderr)
        self.assertIn("green", check.stdout)

    def test_check_exits_one_while_a_gap_remains(self):
        """The policy branch must keep failing closed on an unknown or missing row."""

        class GapGate:
            def __init__(self, root):
                self.root = root

            def validate(self):
                return []

            def report(self):
                return {
                    "schemaVersion": 1,
                    "matrix": surfaces.MATRIX_RELATIVE,
                    "surfaces": list(surfaces.SURFACES),
                    "models": 40,
                    "applicationCapabilities": 5,
                    "capabilities": 1136,
                    "rows": 3403,
                    "byStatus": {
                        "verified": 3402,
                        "missing": 0,
                        "exception": 0,
                        "unknown": 1,
                    },
                    "bySurface": {
                        surface: {
                            "verified": 0,
                            "missing": 0,
                            "exception": 0,
                            "unknown": 0,
                        }
                        for surface in surfaces.SURFACES
                    },
                    "byKind": {},
                    "exceptionsUsed": {},
                    "gaps": [
                        {
                            "scope": "model",
                            "model": "A3004",
                            "capability": "serialNumber",
                            "surface": "cli",
                            "status": "unknown",
                        }
                    ],
                }

        original = surfaces.Gate
        surfaces.Gate = GapGate
        try:
            with contextlib.redirect_stderr(io.StringIO()) as stderr:
                code = surfaces.main(["--check"])
        finally:
            surfaces.Gate = original
        self.assertEqual(1, code)
        self.assertIn("unknown or missing", stderr.getvalue())

    def test_json_report_contains_every_surface(self):
        report = subprocess.run(
            [sys.executable, str(SCRIPT), "--report", "--json"],
            cwd=ROOT,
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(0, report.returncode, report.stderr)
        payload = json.loads(report.stdout)
        self.assertEqual(list(surfaces.SURFACES), payload["surfaces"])
        self.assertEqual(40, payload["models"])
        self.assertEqual(
            payload["rows"],
            sum(sum(counts.values()) for counts in payload["bySurface"].values()),
        )


class InvalidDocumentTest(unittest.TestCase):
    def setUp(self):
        self.gate = load_gate()
        self.gate.data = copy.deepcopy(self.gate.data)

    def errors(self):
        return "\n".join(self.gate.validate())

    def test_duplicate_capability_is_reported(self):
        model = _model(self.gate.data, "A3004")
        duplicate = copy.deepcopy(model["capabilities"][0])
        model["capabilities"].insert(1, duplicate)
        self.assertIn("duplicate capability ids", self.errors())

    def test_missing_surface_is_reported(self):
        model = _model(self.gate.data, "A3004")
        del model["capabilities"][0]["cli"]
        self.assertIn("surfaces must be exactly", self.errors())

    def test_unknown_surface_is_reported(self):
        model = _model(self.gate.data, "A3004")
        model["capabilities"][0]["android"] = "unknown"
        self.assertIn("unexpected surface", self.errors())

    def test_unknown_status_is_reported(self):
        model = _model(self.gate.data, "A3004")
        model["capabilities"][0]["cli"] = {"status": "probably-fine"}
        self.assertIn("is not in", self.errors())

    def test_verified_without_evidence_is_reported(self):
        model = _model(self.gate.data, "A3004")
        model["capabilities"][0]["desktop-reference"] = {"status": "verified"}
        self.assertIn("verified needs evidence", self.errors())

    def test_verified_with_unresolvable_evidence_is_reported(self):
        model = _model(self.gate.data, "A3004")
        model["capabilities"][0]["desktop-reference"]["evidence"] = [
            "source:docs/does-not-exist.md"
        ]
        self.assertIn("does not exist", self.errors())

    def test_modular_verified_needs_a_test_or_run(self):
        model = _model(self.gate.data, "A3004")
        capability = next(
            entry
            for entry in model["capabilities"]
            if entry["id"] == "exportCustomEqualizerProfilesOutput"
        )
        capability["cli"] = {
            "status": "verified",
            "evidence": ["source:lib/src/client/catalog.rs"],
        }
        self.assertIn("needs test: or run: evidence", self.errors())

    def test_unknown_claiming_evidence_is_reported(self):
        model = _model(self.gate.data, "A3004")
        for surface in surfaces.SURFACES:
            model["capabilities"][0][surface] = {
                "status": "unknown",
                "evidence": ["doc:docs/development.md::anything"],
            }
        self.assertIn("unknown must not claim evidence", self.errors())

    def test_undeclared_exception_is_reported(self):
        model = _model(self.gate.data, "A3004")
        capability = next(
            entry for entry in model["capabilities"] if entry["id"] == "serialNumber"
        )
        capability["cli"] = {
            "status": "exception",
            "exception": "EXC-999",
            "evidence": ["doc:docs/development.md::Only the model and firmware are published"],
        }
        self.assertIn("EXC-999", self.errors())
        self.assertIn("is not declared", self.errors())

    def test_exception_outside_its_scope_is_reported(self):
        model = _model(self.gate.data, "A3005")
        capability = next(
            entry for entry in model["capabilities"] if entry["id"] == "serialNumber"
        )
        capability["cli"] = {
            "status": "exception",
            "exception": "EXC-002",
            "evidence": [
                "doc:docs/development.md::Only the model and firmware are published"
            ],
        }
        self.assertIn("does not cover this model", self.errors())

    def test_exception_id_on_non_exception_row_is_reported(self):
        model = _model(self.gate.data, "A3004")
        model["capabilities"][1]["cli"] = {
            "status": "missing",
            "exception": "EXC-001",
            "evidence": ["doc:docs/development.md::not decoded as user settings"],
        }
        self.assertIn("exception is only valid with status exception", self.errors())

    def test_unused_or_stale_exception_is_reported(self):
        self.gate.exceptions = list(self.gate.exceptions) + [
            {
                "id": "EXC-099",
                "models": "all",
                "capabilities": "setting:serialNumber",
                "surfaces": "cli",
                "reason": "a test-only unused exception",
                "evidence": "doc:docs/development.md::Only the model and firmware are published",
            }
        ]
        self.assertIn("never used", self.errors())

        # EXC-098 is used, but it declares A3005 while only the A3004 row cites it.
        model = _model(self.gate.data, "A3004")
        capability = next(
            entry for entry in model["capabilities"] if entry["id"] == "serialNumber"
        )
        capability["cli"] = {
            "status": "exception",
            "exception": "EXC-098",
            "evidence": [
                "doc:docs/development.md::Only the model and firmware are published"
            ],
        }
        self.gate.exceptions = list(self.gate.exceptions) + [
            {
                "id": "EXC-098",
                "models": "A3004, A3005",
                "capabilities": "setting:serialNumber",
                "surfaces": "cli",
                "reason": "a test-only stale scope",
                "evidence": "doc:docs/development.md::Only the model and firmware are published",
            }
        ]
        self.assertIn("declares model(s) no row uses: A3005", self.errors())

    def test_matrix_drift_is_reported(self):
        model = _model(self.gate.data, "A3004")
        model["capabilities"].pop(0)
        self.assertIn("demoSettings rows missing", self.errors())

    def test_backend_drift_is_reported(self):
        model = _model(self.gate.data, "A3004")
        model["backend"]["operations"] = ["identify"]
        self.assertIn("backend.operations diverge", self.errors())

    def test_application_removal_is_reported(self):
        self.gate.data["application"].pop()
        self.assertIn("application inventory is missing", self.errors())

    def test_extra_application_is_reported(self):
        self.gate.data["application"].append(
            {
                "id": "app:unexpected",
                "desktop-reference": "unknown",
                "desktop-session": "unknown",
            }
        )
        self.assertIn("unexpected application capabilities", self.errors())

    def test_top_level_matrix_mismatch_is_reported(self):
        self.gate.data["matrix"] = "docs/other-matrix.json"
        self.assertIn("matrix must be", self.errors())

    def test_top_level_exceptions_mismatch_is_reported(self):
        self.gate.data["exceptions"] = "docs/other-exceptions.md"
        self.assertIn("exceptions must be", self.errors())

    def test_gate_policy_mismatch_is_reported(self):
        self.gate.data["gatePolicy"]["accepting"] = ["verified"]
        self.assertIn("gatePolicy.accepting", self.errors())
        self.assertIn("must cover every status", self.errors())

    def test_run_evidence_must_be_a_run_log(self):
        model = _model(self.gate.data, "A3004")
        capability = next(
            entry
            for entry in model["capabilities"]
            if entry["id"] == "exportCustomEqualizerProfilesOutput"
        )
        capability["cli"] = {
            "status": "verified",
            "evidence": ["run:docs/development.md::PASS anything"],
        }
        self.assertIn("committed run log", self.errors())

    def test_run_evidence_rejects_a_summary_document(self):
        model = _model(self.gate.data, "A3004")
        capability = next(
            entry
            for entry in model["capabilities"]
            if entry["id"] == "exportCustomEqualizerProfilesOutput"
        )
        capability["cli"] = {
            "status": "verified",
            "evidence": [
                "run:docs/evidence/446-tray-panel-acceptance.md::PASS the scale is checked"
            ],
        }
        self.assertIn("committed run log", self.errors())

    def test_run_evidence_needs_a_log_line(self):
        model = _model(self.gate.data, "A3004")
        capability = next(
            entry
            for entry in model["capabilities"]
            if entry["id"] == "exportCustomEqualizerProfilesOutput"
        )
        capability["cli"] = {
            "status": "verified",
            "evidence": ["run:docs/evidence/304-app-check-en-checks.txt"],
        }
        self.assertIn("PASS/FAIL log line", self.errors())


class BrokenDocumentDriverTest(unittest.TestCase):
    """A broken gate exits 2 in both modes so a malformed document never looks green."""

    def make_root(self, directory, corrupt_json=False, schema_version=1):
        docs = Path(directory) / "docs"
        docs.mkdir()
        for name in (
            "model-parity-1.2.json",
            "model-parity-exceptions.md",
            "model-parity-surfaces.json",
        ):
            shutil.copyfile(ROOT / "docs" / name, docs / name)
        data_path = docs / "model-parity-surfaces.json"
        if corrupt_json:
            data_path.write_text('{"schemaVersion": 1,', encoding="utf-8")
        else:
            data = json.loads(data_path.read_text(encoding="utf-8"))
            data["schemaVersion"] = schema_version
            data_path.write_text(json.dumps(data), encoding="utf-8")
        return Path(directory)

    def run_gate(self, root, *arguments):
        return subprocess.run(
            [sys.executable, str(SCRIPT), "--root", str(root), *arguments],
            cwd=ROOT,
            capture_output=True,
            text=True,
            check=False,
        )

    def test_corrupt_json_exits_two(self):
        with tempfile.TemporaryDirectory() as directory:
            root = self.make_root(directory, corrupt_json=True)
            result = self.run_gate(root, "--report")
        self.assertEqual(2, result.returncode, result.stdout + result.stderr)
        self.assertIn("not valid JSON", result.stderr)

    def test_invalid_schema_exits_two(self):
        with tempfile.TemporaryDirectory() as directory:
            root = self.make_root(directory, schema_version=99)
            result = self.run_gate(root, "--check")
        self.assertEqual(2, result.returncode, result.stdout + result.stderr)
        self.assertIn("structural error", result.stderr)


if __name__ == "__main__":
    unittest.main()
