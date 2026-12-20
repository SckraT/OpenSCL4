import importlib.util
import re
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]

READMES = [
    ("README.md.in", "README.md", ("Model", "Name")),
    ("README.ru.md.in", "README.ru.md", ("Модель", "Название")),
]


def load_catalog_check():
    path = ROOT / "scripts" / "check-model-catalog.py"
    spec = importlib.util.spec_from_file_location("check_model_catalog", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class ReadmeTest(unittest.TestCase):
    def test_generated_readme_matches_template_and_device_catalog(self):
        source = (ROOT / "lib/src/device_model.rs").read_text(encoding="utf-8")
        model_enum = source.split("pub enum DeviceModel {", 1)[1].split("\n}", 1)[0]
        models = re.findall(r"\bSoundcore(\w+),", model_enum)
        translations = (ROOT / "lib/i18n/en/openscq30-lib.ftl").read_text(encoding="utf-8")
        names = dict(re.findall(r"(?m)^soundcore-([a-z0-9]+) = (.+)$", translations))
        expected = {model: names[model.lower()] for model in models if model != "Development"}

        for template_name, readme_name, headers in READMES:
            with self.subTest(readme=readme_name):
                template = (ROOT / template_name).read_text(encoding="utf-8")
                readme = (ROOT / readme_name).read_text(encoding="utf-8")
                marker = "@SUPPORTED_DEVICES_TABLE@"
                self.assertEqual(template.count(marker), 1)
                before, _, after = template.partition(marker)
                self.assertTrue(
                    readme.startswith(before),
                    f"Regenerate {readme_name} from {template_name}",
                )
                self.assertTrue(
                    readme.endswith(after),
                    f"Regenerate {readme_name} from {template_name}",
                )
                table = readme[len(before):len(readme) - len(after)]
                rows = [line.split("|")[1:-1] for line in table.splitlines()]
                self.assertEqual([cell.strip() for cell in rows[0]], list(headers))
                actual = {cells[0].strip(): cells[1].strip() for cells in rows[2:]}
                self.assertEqual(len(actual), len(rows) - 2, "Duplicate device rows")
                self.assertEqual(actual, expected, "Regenerate the supported-device catalog")


class CatalogCheckTest(unittest.TestCase):
    def test_matching_catalog_excludes_development(self):
        module = load_catalog_check()
        self.assertEqual(
            module.compare_models(
                ["SoundcoreA3004", "SoundcoreDevelopment"],
                ["SoundcoreA3004"],
            ),
            [],
        )

    def test_duplicate_catalog_code_is_rejected(self):
        module = load_catalog_check()
        errors = module.compare_models(
            ["SoundcoreA3004", "SoundcoreA3004"],
            ["SoundcoreA3004"],
        )
        self.assertTrue(any("duplicate model codes in the catalog" in e for e in errors))
        self.assertTrue(any("SoundcoreA3004" in e for e in errors))

    def test_lost_or_unexpected_catalog_code_is_rejected(self):
        module = load_catalog_check()
        errors = module.compare_models(
            ["SoundcoreA3004"],
            ["SoundcoreA3004", "SoundcoreA3005"],
        )
        self.assertTrue(any("missing=['SoundcoreA3005']" in e for e in errors))
        errors = module.compare_models(
            ["SoundcoreA3004", "SoundcoreA3005"],
            ["SoundcoreA3004"],
        )
        self.assertTrue(any("unexpected=['SoundcoreA3005']" in e for e in errors))

    def test_duplicate_readme_code_is_rejected(self):
        module = load_catalog_check()
        errors = module.compare_models(
            ["SoundcoreA3004"],
            ["SoundcoreA3004", "SoundcoreA3004"],
        )
        self.assertTrue(any("duplicate model codes in README.md" in e for e in errors))


class DeviceModelDocumentationTest(unittest.TestCase):
    """Keep the legacy-route instructions pointing at the shared catalog."""

    LEGACY_PATH = "lib/src/devices/device_model.rs"
    ENUM_PATH = "lib/src/device_model.rs"
    ADAPTER_MARKERS = ("device_registry", "demo_device_registry")

    def test_model_instructions_point_to_the_shared_catalog(self):
        documents = [
            ROOT / "docs" / "device-development.md",
            ROOT / ".agents" / "skills" / "device-protocol" / "SKILL.md",
        ]
        for document in documents:
            with self.subTest(document=document.name):
                text = document.read_text(encoding="utf-8")
                self.assertIn(self.ENUM_PATH, text)
                for line in text.splitlines():
                    if self.LEGACY_PATH not in line:
                        continue
                    self.assertNotIn(
                        "DeviceModel",
                        line,
                        f"{document.name} points the enum at {self.LEGACY_PATH}",
                    )
                    self.assertNotIn(
                        "enum",
                        line,
                        f"{document.name} points the enum at {self.LEGACY_PATH}",
                    )
                    self.assertNotIn(
                        "variant",
                        line,
                        f"{document.name} points a variant at {self.LEGACY_PATH}",
                    )
                    self.assertTrue(
                        any(marker in line for marker in self.ADAPTER_MARKERS),
                        f"{document.name} mentions {self.LEGACY_PATH} outside the legacy adapter: {line}",
                    )
