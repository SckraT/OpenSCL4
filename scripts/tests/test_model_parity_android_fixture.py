"""Check the Android inventory against the committed legacy demo catalog fixture.

`docs/model-parity-android-legacy-demo.json` is the sanitised output of the
legacy demo drivers at ROOT_SHA.  The Rust test
`lib/tests/android_parity_demo_catalog.rs` checks it against the live demo
devices; these tests recompute the model-specific values/availability text of
all 40 models from that fixture, so every one of the 1131 setting types,
ranges, options, actions and control dependencies has a committed source.
"""

import importlib.util
import json
import re
import sys
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
FACTS_SCRIPT = ROOT / "scripts/model_parity_android_facts.py"
FIXTURE_PATH = ROOT / "docs/model-parity-android-legacy-demo.json"
MANIFEST_PATH = ROOT / "docs/model-parity-android.json"
REGISTRY_PATH = ROOT / "docs/model-parity-1.2.json"
MAC_LITERAL = re.compile(r"(?<![0-9A-Fa-f:])(?:[0-9A-Fa-f]{2}:){5}[0-9A-Fa-f]{2}(?![0-9A-Fa-f:])")

SPEC = importlib.util.spec_from_file_location("model_parity_android_facts", FACTS_SCRIPT)
facts_module = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = facts_module
SPEC.loader.exec_module(facts_module)


def load_fixture():
    return json.loads(FIXTURE_PATH.read_text(encoding="utf-8"))


def load_manifest():
    return json.loads(MANIFEST_PATH.read_text(encoding="utf-8"))


def load_registry():
    return json.loads(REGISTRY_PATH.read_text(encoding="utf-8"))


def fixture_model(fixture, code):
    return fixture["models"][code]


class FixtureCompletenessTest(unittest.TestCase):
    def setUp(self):
        self.fixture = load_fixture()
        self.manifest = load_manifest()
        self.registry = load_registry()
        self.by_code = {model["code"]: model for model in self.registry["models"]}

    def test_fixture_covers_every_registry_model_and_capability(self):
        self.assertEqual(self.manifest["sourceRevision"], self.fixture["sourceRevision"])
        codes = [model["code"] for model in self.registry["models"]]
        self.assertEqual(set(codes), set(self.fixture["models"]))
        self.assertEqual(40, len(self.fixture["models"]))
        total = 0
        for code in codes:
            expected = {
                capability
                for ids in self.by_code[code]["demoSettings"].values()
                for capability in ids
            }
            settings = fixture_model(self.fixture, code)["settings"]
            ids = [setting["id"] for setting in settings]
            with self.subTest(model=code):
                self.assertEqual(len(ids), len(set(ids)))
                self.assertEqual(expected, set(ids))
            total += len(ids)
        self.assertEqual(1131, total)

    def test_fixture_and_manifest_contain_no_mac_literal(self):
        for path, text in (
            (FIXTURE_PATH, FIXTURE_PATH.read_text(encoding="utf-8")),
            (MANIFEST_PATH, MANIFEST_PATH.read_text(encoding="utf-8")),
        ):
            with self.subTest(path=path.name):
                self.assertEqual([], MAC_LITERAL.findall(text))
        peer_values = next(
            row["values"]
            for model in self.manifest["models"]
            if model["code"] == "A3936"
            for row in model["rows"]
            if row["operation"] == "read-settings"
        )
        self.assertIn("3 peer-записей (значения скрыты)", peer_values)

    def test_fixture_hidden_and_disabled_match_the_shared_control_rule(self):
        for code, model in self.fixture["models"].items():
            facts = facts_module.facts_map(model["settings"])
            hidden = [
                setting["id"]
                for setting in model["settings"]
                if facts_module.setting_control(facts, setting["id"]) == "Hidden"
            ]
            disabled = [
                setting["id"]
                for setting in model["settings"]
                if facts_module.setting_control(facts, setting["id"]) == "Disabled"
            ]
            with self.subTest(model=code):
                self.assertEqual(model["hidden"], hidden)
                self.assertEqual(model["disabled"], disabled)

    def test_every_manifest_model_row_is_recomputed_from_the_fixture(self):
        for model in self.manifest["models"]:
            code = model["code"]
            fixture = fixture_model(self.fixture, code)
            settings = fixture["settings"]
            facts = facts_module.facts_map(settings)
            registry_model = self.by_code[code]
            groups = registry_model["demoSettings"]
            all_caps = [
                capability
                for group in ("information", "controls", "actions")
                for capability in groups.get(group, [])
            ]
            writable = [
                capability
                for group in ("controls", "actions")
                for capability in groups.get(group, [])
            ]
            actions = groups.get("actions", [])
            driver = model["legacyDriver"]
            has_tws = "twsStatus" in all_caps
            rows = {row["operation"]: row for row in model["rows"]}
            expected = {
                "read-settings": {
                    "values": facts_module.read_values_text(driver, settings),
                    "availability": facts_module.read_availability_text(
                        all_caps, has_tws, facts
                    ),
                },
                "write-settings": {
                    "values": facts_module.write_values_text(
                        driver, writable, actions, settings
                    ),
                    "availability": facts_module.write_availability_text(
                        writable, has_tws, actions, facts
                    ),
                },
                "read-settings-notification": {
                    "values": facts_module.notification_values_text(all_caps, facts),
                    "availability": facts_module.notification_availability_text(
                        code, all_caps, has_tws, facts
                    ),
                },
                "read-settings-widget": {
                    "values": facts_module.widget_values_text(code, settings),
                    "availability": facts_module.widget_availability_text(
                        code, all_caps, has_tws, facts
                    ),
                },
            }
            for operation, fields in expected.items():
                for field, text in fields.items():
                    with self.subTest(model=code, operation=operation, field=field):
                        self.assertEqual(rows[operation][field], text)

    def test_write_availability_counts_only_write_scope(self):
        for model in self.manifest["models"]:
            code = model["code"]
            registry_model = self.by_code[code]
            writable = [
                capability
                for group in ("controls", "actions")
                for capability in registry_model["demoSettings"].get(group, [])
            ]
            row = next(row for row in model["rows"] if row["operation"] == "write-settings")
            with self.subTest(model=code):
                self.assertIn(
                    f"{len(writable)} возможностей записи", row["availability"]
                )
        a3954 = next(model for model in self.manifest["models"] if model["code"] == "A3954")
        row = next(row for row in a3954["rows"] if row["operation"] == "write-settings")
        self.assertIn("остальные 40 — Available (всего 44 возможностей записи)", row["availability"])
        self.assertNotIn("остальные 55", row["availability"])


if __name__ == "__main__":
    unittest.main()
