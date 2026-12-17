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
TEST_REF = (
    "test:android/app/src/test/java/com/oppzippy/openscq30/ui/"
    "DeviceSettingsWriteTest.kt::"
    "appliedSettingClearsPendingOnlyAfterTheConfirmedStateIsVisible"
)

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
    row["evidence"] = ["source:lib/src/api/device.rs::set_setting_values"]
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
            "evidence": "source:lib/src/api/device.rs::set_setting_values",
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
                    self.gate._resolve_reference(call_site["ref"]),
                    call_site["ref"],
                )

    def test_report_totals_are_consistent(self):
        report = self.gate.report()
        self.assertEqual(40, report["models"])
        self.assertEqual(160, report["modelRows"])
        self.assertEqual(34, report["applicationRows"])
        self.assertEqual(194, report["rows"])
        self.assertEqual(1131, report["capabilities"])
        self.assertEqual(1131, report["coveredCapabilities"])
        self.assertEqual(82, report["capabilityGaps"])
        self.assertEqual(19, report["openCapabilityGaps"])
        self.assertEqual(63, report["resolvedCapabilityGaps"])
        self.assertEqual(report["rows"], sum(report["byStatus"].values()))
        self.assertEqual(0, report["blockingA0"])
        self.assertEqual(46, report["blockingA6"])
        self.assertEqual(27, len(report["gaps"]))
        self.assertEqual(167, report["byStatus"]["verified"])
        self.assertEqual(27, report["byStatus"]["gap"])
        self.assertEqual(0, report["byStatus"]["exception"])
        self.assertEqual(0, report["byStatus"]["unknown"])
        self.assertEqual({}, report["exceptionsUsed"])
        self.assertEqual(123, report["capabilityExceptions"])
        self.assertEqual({"AEXC-001": 123}, report["capabilityExceptionsUsed"])
        self.assertEqual({"OD-001"}, set(self.gate.data["ownerDecisions"]))
        self.assertEqual(
            {"leftDoublePress", "leftLongPress", "leftSinglePress",
             "rightDoublePress", "rightLongPress", "rightSinglePress"},
            {g["capability"] for m in self.gate.data["models"] if m["code"] in ("A3931", "A3935")
             for g in m["capabilityGaps"] if g["status"] == "gap"},
        )
        expected_gap_caps = {
            "A3028": {"autoPowerOff"},
            "A3029": {"autoPowerOff"},
            "A3951": {"noiseCancelingMode", "transparencyMode", "customNoiseCanceling"},
            "A3955": {"immersiveExperience"},
            "A3909": {"batteryLevelLeft"},
        }
        expected_write_gap_models = {"A3028", "A3029", "A3951", "A3955", "A3931", "A3935"}
        gap_caps_total = 0
        for model in self.gate.data["models"]:
            code = model["code"]
            caps = {g["capability"] for g in model["capabilityGaps"] if g["status"] == "gap"}
            if code in ("A3931", "A3935"):
                expected = {"leftDoublePress", "leftLongPress", "leftSinglePress",
                            "rightDoublePress", "rightLongPress", "rightSinglePress"}
            else:
                expected = expected_gap_caps.get(code, set())
            self.assertEqual(expected, caps, code)
            gap_caps_total += len(caps)
            for entry in model["capabilityGaps"]:
                if entry["status"] == "gap":
                    self.assertEqual("#431", entry["ticket"])
                    self.assertNotIn("evidence", entry)
                    self.assertIn("владелец", entry["reason"])
                else:
                    self.assertEqual("resolved", entry["status"])
            for row in model["rows"]:
                with self.subTest(model=code, operation=row["operation"]):
                    if row["operation"] == "write-settings":
                        expected_status = "gap" if code in expected_write_gap_models else "verified"
                        self.assertEqual(expected_status, row["status"])
                        if expected_status == "gap":
                            self.assertEqual("#431", row["gap"]["ticket"])
                            self.assertNotIn("evidence", row)
                    else:
                        expected_status = "gap" if code in expected_gap_caps or code in ("A3931", "A3935") else "verified"
                        self.assertEqual(expected_status, row["status"])
                        self.assertIn("capabilityExceptions", row)
                        expected_serial = {"serialNumber": "AEXC-001"}
                        if code == "A3954":
                            expected_serial["caseSerialNumber"] = "AEXC-001"
                        self.assertEqual(expected_serial, row["capabilityExceptions"])
                        if expected_status == "verified":
                            self.assertTrue(row["evidence"])
                            self.assertTrue(any(r.startswith(("test:", "run:")) for r in row["evidence"]))
        self.assertEqual(19, gap_caps_total)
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
        self.assertEqual("gap", a3931_read["status"])
        self.assertEqual({"serialNumber": "AEXC-001"}, a3931_read["capabilityExceptions"])
        self.assertEqual("#431", a3931_read["gap"]["ticket"])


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
        entry["evidence"] = ["source:lib/src/api/device.rs::set_setting_values"]
        self.assertIn(
            "resolved capabilityGap needs test: or run: evidence", self.errors()
        )
        entry["evidence"] = [
            "test:android/app/src/test/java/com/oppzippy/openscq30/ui/"
            "DeviceSettingsWriteTest.kt::"
            "appliedSettingClearsPendingOnlyAfterTheConfirmedStateIsVisible"
        ]
        self.assertEqual([], self.gate.validate())

    def test_open_capability_gap_with_evidence_is_reported(self):
        entry = _model(self.gate.data, "A3004")["capabilityGaps"][0]
        entry["status"] = "gap"
        entry["evidence"] = ["source:lib/src/api/device.rs::set_setting_values"]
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
        row["evidence"] = ["source:lib/src/api/device.rs::set_setting_values"]
        self.assertIn("unknown must not claim evidence", self.errors())

    # -- exceptions -----------------------------------------------------

    def test_undeclared_exception_is_reported(self):
        model = _model(self.gate.data, "A3004")
        row = _row(model, "read-settings", "device-settings-read")
        row.pop("gap", None)
        row["status"] = "exception"
        row["exception"] = "AEXC-999"
        row["evidence"] = ["source:lib/src/api/device.rs::set_setting_values"]
        errors = self.errors()
        self.assertIn("AEXC-999", errors)
        self.assertIn("is not declared", errors)

    def test_desktop_exception_id_is_rejected(self):
        model = _model(self.gate.data, "A3004")
        row = _row(model, "read-settings", "device-settings-read")
        row.pop("gap", None)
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
                "evidence": "source:lib/src/api/device.rs::set_setting_values",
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
        row["evidence"] = ["source:lib/src/api/device.rs::set_setting_values"]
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
        row["capabilityExceptions"]["leftDoublePress"] = "AEXC-001"
        errors = self.errors()
        self.assertIn("does not cover capability leftDoublePress", errors)
        self.assertEqual("gap", row["status"])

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
            "test:lib/src/api/device.rs::set_setting_values": "is not a declared #[test] function",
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
            "test:android/app/src/test/java/com/oppzippy/openscq30/ui/"
            "OpenSCQ30RootViewModelTest.kt::removingAnotherSavedDevicePreservesTheActiveConnection",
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
        self.assertIn("40 models", result.stdout)
        self.assertIn("1131 capabilities", result.stdout)
        self.assertIn("160 model rows + 34 application rows = 194", result.stdout)
        self.assertIn("blocking:    A0 0, A6 strict 46", result.stdout)
        self.assertIn("82 shared-surface capability gaps (19 open, 63 resolved)", result.stdout)
        self.assertRegex(result.stdout, r"verified\s+167\b")
        self.assertRegex(result.stdout, r"gap\s+27\b")
        self.assertRegex(result.stdout, r"exception\s+0\b")
        self.assertIn("Tracked gaps: 27", result.stdout)
        self.assertIn("Exceptions used:", result.stdout)
        self.assertIn("AEXC-001", result.stdout)
        self.assertIn("123 capability rows", result.stdout)

    def test_a0_check_is_green_on_the_complete_inventory(self):
        result = self.run_script("--check")
        self.assertEqual(0, result.returncode, result.stderr)
        self.assertIn("green in A0 mode", result.stdout)
        self.assertIn("46 blocking item(s) remain for A6: 27 row gap(s), 19 open capabilityGap(s)", result.stdout)

    def test_a6_strict_check_is_red_with_owner_rejected_gaps(self):
        result = self.run_script("--check", "--strict")
        self.assertEqual(1, result.returncode, result.stdout + result.stderr)
        self.assertNotIn("green in A6 strict mode", result.stdout)
        self.assertIn("46 blocking item(s) in A6 strict mode (27 row(s), 19 open capabilityGap(s))", result.stderr)
        for gap in ("A3028/read-settings/device-settings-read", "A3951/write-settings/device-settings-write"):
            self.assertIn(gap, result.stderr)

    def test_json_report_contains_the_counts(self):
        result = self.run_script("--report", "--json")
        self.assertEqual(0, result.returncode, result.stderr)
        payload = json.loads(result.stdout)
        self.assertEqual(40, payload["models"])
        self.assertEqual(194, payload["rows"])
        self.assertEqual(160, payload["modelRows"])
        self.assertEqual(34, payload["applicationRows"])
        self.assertEqual(82, payload["capabilityGaps"])
        self.assertEqual(19, payload["openCapabilityGaps"])
        self.assertEqual(63, payload["resolvedCapabilityGaps"])
        self.assertEqual(1131, payload["coveredCapabilities"])
        self.assertEqual(46, payload["blockingA6"])
        self.assertEqual(0, payload["blockingA0"])
        self.assertEqual(27, len(payload["gaps"]))
        self.assertEqual(167, payload["byStatus"]["verified"])
        self.assertEqual(27, payload["byStatus"]["gap"])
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

    def test_a6_strict_diagnoses_broken_test_references_despite_the_46_gaps(self):
        # On the untouched copy the strict gate is still honestly red with the
        # same 46 owner-rejected gap blockers.
        with tempfile.TemporaryDirectory() as directory:
            root = self.make_root(directory)
            baseline = self.run_script("--root", str(root), "--check", "--strict")
        self.assertEqual(1, baseline.returncode, baseline.stdout + baseline.stderr)
        self.assertIn(
            "46 blocking item(s) in A6 strict mode (27 row(s), 19 open capabilityGap(s))",
            baseline.stderr,
        )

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
                    # The copy keeps the same 46 gap blockers in its report; the
                    # broken reference is diagnosed independently of them.
                    gate = android.AndroidGate(root)
                    errors = gate.validate()
                    blocking = gate.report()["blockingA6"]
                self.assertEqual(2, result.returncode, result.stdout + result.stderr)
                self.assertIn("structural error", result.stderr)
                self.assertIn(expected, result.stderr)
                self.assertIn(
                    "A3954/write-settings/device-settings-write: test evidence",
                    result.stderr,
                )
                self.assertNotIn("blocking item(s) in A6 strict mode", result.stderr)
                self.assertTrue(any(expected in error for error in errors), errors)
                self.assertEqual(46, blocking)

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
        self.assertEqual(1, result.returncode, result.stdout + result.stderr)
        self.assertIn("27 row(s), 82 open capabilityGap(s)", result.stderr)

    def test_strict_copy_reports_the_same_owner_rejected_gaps(self):
        with tempfile.TemporaryDirectory() as directory:
            root = self.make_root(directory)
            result = self.run_script("--root", str(root), "--check", "--strict")
        self.assertEqual(1, result.returncode, result.stdout + result.stderr)
        self.assertIn("46 blocking item(s) in A6 strict mode (27 row(s), 19 open capabilityGap(s))", result.stderr)


class AndroidWorkflowTest(unittest.TestCase):
    def test_android_workflow_requires_the_strict_gate_and_native_script_tests(self):
        text = (ROOT / ".github/workflows/test-android.yml").read_text(encoding="utf-8")
        self.assertIn("scripts/model_parity_android.py --check --strict", text)
        self.assertIn("scripts/model_parity_android.py --check", text)
        self.assertIn("scripts/model_parity_surfaces.py --check", text)
        self.assertIn("python3 -m unittest discover -s scripts/tests", text)
        self.assertIn("cargo test --locked -p openscq30-android -p openscl4-profiles", text)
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
