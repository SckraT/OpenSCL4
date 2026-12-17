"""A6.1.2 (#467): A3909 batteryLevelLeft virtual-acceptance evidence.

The committed registry records carry the masked captured state, the
independently derived reconstructions and the legacy expectations.  These tests
pin that coverage and prove that the shared contract validator rejects a
dropped value, a fabricated zero, an unlabelled reconstruction or a broken
oracle reference in a copy of the committed records.
"""

import copy
import importlib.util
import json
import sys
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
CONTRACT_PATH = ROOT / "scripts/model_parity_android_contract.py"
FIXTURES_PATH = ROOT / "docs/model-parity-android-fixtures.json"

SPEC = importlib.util.spec_from_file_location(
    "model_parity_android_contract_a3909", CONTRACT_PATH
)
contract = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = contract
SPEC.loader.exec_module(contract)

CAPTURED = "a3909.batteryLevelLeft.captured-disconnected-left-absent"
BOTH_DIFFERENT = "a3909.batteryLevelLeft.reconstructed-both-different-levels"
SWAPPED = "a3909.batteryLevelLeft.reconstructed-swapped-sides"
RIGHT_ONLY = "a3909.batteryLevelLeft.reconstructed-right-only-connected-tws"
LEFT_ONLY = "a3909.batteryLevelLeft.reconstructed-left-only"
BOTH_ABSENT = "a3909.batteryLevelLeft.reconstructed-both-absent"
ACTUAL_ZERO = "a3909.batteryLevelLeft.reconstructed-actual-zero-left"
DISCONNECTED_BOTH = "a3909.batteryLevelLeft.reconstructed-disconnected-both-present"
A3909_FIXTURE_IDS = (
    CAPTURED,
    BOTH_DIFFERENT,
    SWAPPED,
    RIGHT_ONLY,
    LEFT_ONLY,
    BOTH_ABSENT,
    ACTUAL_ZERO,
    DISCONNECTED_BOTH,
)

# Each fixture's `test` reference must name a test that really executes that
# exact state variant, not merely a test that exists somewhere.  The contract
# validator checks existence; this pin records the reviewed exact-state mapping.
EXPECTED_FIXTURE_TESTS = {
    CAPTURED: "test:android/src/modular/parity_a3909_tests.rs::a3909_captured_disconnected_capture_keeps_left_level_absent",
    BOTH_DIFFERENT: "test:android/src/modular/parity_a3909_tests.rs::a3909_battery_scale_covers_every_step_without_swapping_sides",
    SWAPPED: "test:android/src/modular/parity_a3909_tests.rs::a3909_battery_scale_covers_every_step_without_swapping_sides",
    RIGHT_ONLY: "test:android/src/modular/parity_a3909_tests.rs::a3909_tws_flag_does_not_imply_a_level_and_absence_is_never_zero_percent",
    LEFT_ONLY: "test:android/src/modular/parity_a3909_tests.rs::a3909_tws_flag_does_not_imply_a_level_and_absence_is_never_zero_percent",
    BOTH_ABSENT: "test:android/src/modular/parity_a3909_tests.rs::a3909_battery_variants_do_not_change_equalizer_availability_or_other_rows",
    ACTUAL_ZERO: "test:core/crates/session/tests/a3909_battery.rs::a3909_session_view_reports_reconstructed_battery_scale_sides_and_absence",
    DISCONNECTED_BOTH: "test:android/src/modular/parity_a3909_tests.rs::a3909_tws_flag_does_not_imply_a_level_and_absence_is_never_zero_percent",
}


class A3909FixtureContractTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.registry = json.loads(FIXTURES_PATH.read_text(encoding="utf-8"))
        cls.records = {
            record["id"]: record
            for record in cls.registry["fixtures"]
            if isinstance(record, dict) and record.get("model") == "A3909"
        }

    def test_committed_registry_contains_the_a3909_battery_variants(self):
        self.assertEqual(set(A3909_FIXTURE_IDS), set(self.records))
        for fixture_id in A3909_FIXTURE_IDS:
            record = self.records[fixture_id]
            self.assertEqual("batteryLevelLeft", record["capability"])
            self.assertEqual("A3909", record["model"])
            self.assertEqual(
                [],
                contract.validate_fixture_record(record, ROOT),
                fixture_id,
            )

    def test_fixture_references_name_tests_that_execute_each_exact_state(self):
        self.assertEqual(set(EXPECTED_FIXTURE_TESTS), set(A3909_FIXTURE_IDS))
        for fixture_id, expected_reference in EXPECTED_FIXTURE_TESTS.items():
            with self.subTest(fixture_id=fixture_id):
                self.assertEqual(
                    expected_reference,
                    self.records[fixture_id]["test"],
                    f"{fixture_id}: fixture test reference must match the test executing this state",
                )

    def test_captured_left_absence_is_unavailable_and_never_zero(self):
        record = self.records[CAPTURED]
        self.assertEqual("legacy_reference", record["provenance"]["kind"])
        self.assertEqual("Unavailable", record["expected"]["availability"]["state"])
        self.assertEqual("absent", record["expected"]["read"]["state"])
        self.assertNotIn("value", record["expected"]["read"])
        self.assertEqual("not_applicable", record["expected"]["write"]["state"])
        self.assertEqual("NotApplicable", record["expected"]["write"]["outcome"])
        self.assertEqual(0xFF, record["state"]["flags"]["leftLevelRaw"])
        self.assertEqual(5, record["state"]["flags"]["rightLevelRaw"])
        self.assertIn("not a hardware capture", record["evidenceBoundary"])

    def test_reconstructed_reported_left_levels_use_literal_legacy_percentages(self):
        for fixture_id, expected in (
            (BOTH_DIFFERENT, "20%"),
            (SWAPPED, "80%"),
            (LEFT_ONLY, "40%"),
            (ACTUAL_ZERO, "0%"),
            (DISCONNECTED_BOTH, "80%"),
        ):
            with self.subTest(fixture_id=fixture_id):
                record = self.records[fixture_id]
                self.assertEqual("reconstruction", record["provenance"]["kind"])
                self.assertEqual("Available", record["expected"]["availability"]["state"])
                self.assertEqual("present", record["expected"]["read"]["state"])
                self.assertEqual(expected, record["expected"]["read"]["value"])
                self.assertEqual("not_applicable", record["expected"]["write"]["state"])
                self.assertEqual("NotApplicable", record["expected"]["write"]["outcome"])
                self.assertNotIn("stateAfter", record["expected"]["write"])
                self.assertIn("not a hardware capture", record["evidenceBoundary"])
                self.assertTrue(
                    any(
                        "left_side_present" in reference
                        for reference in record["expected"]["basis"]
                    ),
                    "the legacy presence rule is an oracle for every variant",
                )

    def test_absent_left_reconstructions_are_unavailable_and_never_claim_zero(self):
        for fixture_id in (RIGHT_ONLY, BOTH_ABSENT):
            with self.subTest(fixture_id=fixture_id):
                record = self.records[fixture_id]
                self.assertEqual("reconstruction", record["provenance"]["kind"])
                self.assertEqual("Unavailable", record["expected"]["availability"]["state"])
                self.assertEqual("absent", record["expected"]["read"]["state"])
                self.assertNotIn("value", record["expected"]["read"])
                self.assertEqual(0xFF, record["state"]["flags"]["leftLevelRaw"])

    def test_fixture_negative_mutations_are_rejected(self):
        record = copy.deepcopy(self.records[CAPTURED])
        reconstructed_record = copy.deepcopy(self.records[BOTH_DIFFERENT])
        mutations = [
            (
                "invent an available left row",
                lambda r: r["expected"]["availability"].__setitem__("state", "Available"),
            ),
            (
                "invent a 0% read value for an absent side",
                lambda r: r["expected"]["read"].__setitem__("value", "0%"),
            ),
            (
                "drop the provenance basis",
                lambda r: r["provenance"].__setitem__("basis", []),
            ),
            (
                "point the test at a missing function",
                lambda r: r.__setitem__(
                    "test",
                    "test:android/src/modular/parity_a3909_tests.rs::missingBatteryTest",
                ),
            ),
            (
                "use a non-device source as the legacy oracle",
                lambda r: r["provenance"]["legacySource"].__setitem__(
                    "path", "lib/src/client/battery.rs"
                ),
            ),
            (
                "drop the non-hardware boundary statement",
                lambda r: r.__setitem__("evidenceBoundary", "Masked legacy fixture."),
            ),
            (
                "claim a stateAfter for an information capability",
                lambda r: r["expected"]["write"].__setitem__(
                    "stateAfter", {"batteryLevelLeft": "40%"}
                ),
            ),
            (
                "smuggle an unexpected exception field",
                lambda r: r.__setitem__("exception", "AEXC-999"),
            ),
        ]
        for name, mutate in mutations:
            with self.subTest(mutation=name):
                mutated = copy.deepcopy(record)
                mutate(mutated)
                errors = contract.validate_fixture_record(mutated, ROOT)
                self.assertNotEqual([], errors, name)
        with self.subTest(mutation="claim reconstruction without the reconstruction kind"):
            reconstructed_record["provenance"]["kind"] = "legacy_reference"
            errors = contract.validate_fixture_record(reconstructed_record, ROOT)
            self.assertNotEqual([], errors)


if __name__ == "__main__":
    unittest.main()
