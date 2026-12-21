import importlib.util
import re
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]

READMES = [
    ("README.md.in", "README.md", ("Model", "Name")),
    ("README.ru.md.in", "README.ru.md", ("Модель", "Название")),
]

MODEL_INSTRUCTION_DOCUMENTS = (
    "docs/device-development.md",
    ".agents/skills/device-protocol/SKILL.md",
)
LEGACY_MODEL_PATH = "lib/src/devices/device_model.rs"
SHARED_MODEL_PATH = "lib/src/device_model.rs"
ADAPTER_MARKERS = re.compile(r"\b(?:device_registry|demo_device_registry)\b")
CATALOG_TERMS = re.compile(
    r"\b(?:DeviceModel|enum|variants?|models?|вариант\w*|модел\w*)\b",
    re.IGNORECASE,
)
INSTRUCTION_INDICATOR = re.compile(
    r"\b(?:"
    r"add|adds|adding|added|edit|edits|editing|create|creates|creating|"
    r"register|registers|registering|update|updates|updating|modify|modifies|modifying|"
    r"insert|inserts|inserting|append|appends|declare|declares|define|defines|"
    r"extend|extends|implement|implements|"
    r"are\s+added|is\s+added|should\s+be\s+added|must\s+be\s+added|to\s+be\s+added|"
    r"by\s+editing|by\s+adding|by\s+registering|"
    r"добавить|добавлять|добавьте|добавляется|добавляются|создать|создайте|создавать|"
    r"зарегистрировать|зарегистрируйте|регистрировать|изменить|измените|обновить|обновите|"
    r"внести|внесите|прописать|пропишите|указать|укажите|объявить|объявите|"
    r"определить|определите|реализовать|реализуйте|расширить|расширьте|"
    r"нужно\s+добавить|необходимо\s+добавить|должен\s+быть\s+добавлен|должна\s+быть\s+добавлена"
    r")\b",
    re.IGNORECASE,
)
# Only an explicit statement about a former location is accepted next to the
# legacy path; bare words such as "previously" or "прежний" are not enough.
EXPLICIT_HISTORICAL_MARKERS = re.compile(
    r"\b(?:"
    r"lived\s+in|"
    r"was\s+located\s+in|"
    r"were\s+located\s+in|"
    r"moved\s+from|"
    r"(?:old|original)\s+location\s+(?:was|is)|"
    r"находился\s+в|находилась\s+в|располагался\s+в|располагалась\s+в"
    r")\b",
    re.IGNORECASE,
)
LEADING_MARKDOWN = re.compile(r"^\s*(?:#{1,6}\s+|(?:[-*+]|\d+[.)]|\(\d+\))\s+)")
INLINE_MARKDOWN = re.compile(r"\*\*|__|`")
LIST_ITEM_START = re.compile(r"^\s*(?:[-*+]|\d+[.)]|\(\d+\))\s+")
HEADING_START = re.compile(r"^\s*#{1,6}\s+")
TABLE_ROW_START = re.compile(r"^\s*\|")
QUOTE_START = re.compile(r"^\s*>")
FENCE_START = re.compile(r"^\s*```")
RUST_NON_PUBLIC_MODELS = re.compile(
    r"const\s+NON_PUBLIC_MODEL_NAMES\s*:\s*&\[&str\]\s*=\s*&\[(?P<names>.*?)\];",
    re.DOTALL,
)
GENERATOR_NON_PUBLIC_MODELS = re.compile(r'select\(\.model != "([^"]+)"\)')


def load_catalog_check():
    path = ROOT / "scripts" / "check-model-catalog.py"
    spec = importlib.util.spec_from_file_location("check_model_catalog", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def normalize_markdown_line(line: str) -> str:
    line = LEADING_MARKDOWN.sub("", line, count=1)
    return INLINE_MARKDOWN.sub("", line)


def iter_clauses(text: str):
    chars = []
    line_numbers = []
    clauses = []
    in_fence = False

    def flush():
        nonlocal chars, line_numbers
        if not chars:
            return
        start = 0
        for index, char in enumerate(chars):
            boundary = char in ";!?"
            if char == "." and (
                index + 1 == len(chars) or chars[index + 1].isspace()
            ):
                boundary = True
            if boundary:
                clause_text = "".join(chars[start:index + 1])
                if clause_text.strip():
                    clauses.append((clause_text, line_numbers[start:index + 1]))
                start = index + 1
        if start < len(chars):
            clause_text = "".join(chars[start:])
            if clause_text.strip():
                clauses.append((clause_text, line_numbers[start:]))
        chars = []
        line_numbers = []

    def append_line(number, line):
        if chars:
            chars.append(" ")
            line_numbers.append(number)
        for char in line:
            chars.append(char)
            line_numbers.append(number)

    for number, raw_line in enumerate(text.splitlines(), start=1):
        if FENCE_START.match(raw_line):
            flush()
            in_fence = not in_fence
            continue
        if in_fence:
            flush()
            append_line(number, raw_line)
            flush()
            continue
        if not raw_line.strip():
            flush()
            continue
        if (
            LIST_ITEM_START.match(raw_line)
            or HEADING_START.match(raw_line)
            or TABLE_ROW_START.match(raw_line)
            or QUOTE_START.match(raw_line)
        ):
            flush()
        append_line(number, normalize_markdown_line(raw_line))
        if (
            HEADING_START.match(raw_line)
            or TABLE_ROW_START.match(raw_line)
            or QUOTE_START.match(raw_line)
        ):
            flush()
    flush()
    return clauses


def device_model_documentation_errors(text: str, name: str = "document") -> list[str]:
    errors = []
    if SHARED_MODEL_PATH not in text:
        errors.append(f"{name} does not reference {SHARED_MODEL_PATH}")
    for clause, clause_lines in iter_clauses(text):
        index = clause.find(LEGACY_MODEL_PATH)
        if index == -1:
            continue
        number = clause_lines[index]
        snippet = clause.strip()
        if INSTRUCTION_INDICATOR.search(clause):
            errors.append(
                f"{name}:{number} references {LEGACY_MODEL_PATH} in an imperative model "
                f"instruction: {snippet}"
            )
            continue
        if EXPLICIT_HISTORICAL_MARKERS.search(clause):
            continue
        if CATALOG_TERMS.search(clause):
            errors.append(
                f"{name}:{number} references {LEGACY_MODEL_PATH} in a model instruction "
                f"without an explicit historical marker: {snippet}"
            )
            continue
        if ADAPTER_MARKERS.search(clause):
            continue
        errors.append(
            f"{name}:{number} references {LEGACY_MODEL_PATH} without a legacy adapter "
            f"or explicit historical marker: {snippet}"
        )
    return errors


def model_instruction_document_errors(root: Path = ROOT) -> list[str]:
    errors = []
    for relative in MODEL_INSTRUCTION_DOCUMENTS:
        document = root / relative
        errors.extend(
            device_model_documentation_errors(
                document.read_text(encoding="utf-8"), relative
            )
        )
    return errors


def public_model_exclusion_errors(
    rust_source: str, generator_source: str, python_exclusions: set[str]
) -> list[str]:
    errors = []
    match = RUST_NON_PUBLIC_MODELS.search(rust_source)
    if match is None:
        errors.append(
            "lib/src/device_model.rs tests must define NON_PUBLIC_MODEL_NAMES"
        )
    else:
        rust_exclusions = set(re.findall(r'"([^"]+)"', match.group("names")))
        if rust_exclusions != python_exclusions:
            errors.append(
                "Rust and Python public model exclusions differ: "
                f"rust={sorted(rust_exclusions)} python={sorted(python_exclusions)}"
            )
    generator_exclusions = set(GENERATOR_NON_PUBLIC_MODELS.findall(generator_source))
    if generator_exclusions != python_exclusions:
        errors.append(
            "scripts/generate-readme exclusions differ: "
            f"generator={sorted(generator_exclusions)} python={sorted(python_exclusions)}"
        )
    return errors


class ReadmeTest(unittest.TestCase):
    def test_generated_readme_matches_template_and_device_catalog(self):
        catalog = load_catalog_check()
        source = (ROOT / "lib/src/device_model.rs").read_text(encoding="utf-8")
        model_enum = source.split("pub enum DeviceModel {", 1)[1].split("\n}", 1)[0]
        models = re.findall(r"\b(Soundcore\w+),", model_enum)
        translations = (ROOT / "lib/i18n/en/openscq30-lib.ftl").read_text(encoding="utf-8")
        names = dict(re.findall(r"(?m)^soundcore-([a-z0-9]+) = (.+)$", translations))
        expected = {
            model.removeprefix("Soundcore"): names[model.removeprefix("Soundcore").lower()]
            for model in catalog.public_models(models)
        }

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

    def test_public_model_exclusions_match_rust_and_readme_generator(self):
        module = load_catalog_check()
        errors = public_model_exclusion_errors(
            (ROOT / "lib/src/device_model.rs").read_text(encoding="utf-8"),
            (ROOT / "scripts/generate-readme").read_text(encoding="utf-8"),
            set(module.NON_PUBLIC_MODELS),
        )
        self.assertEqual(errors, [], "\n".join(errors))


class DeviceModelDocumentationTest(unittest.TestCase):
    """Keep the legacy-route instructions pointing at the shared catalog."""

    def test_model_instructions_point_to_the_shared_catalog(self):
        errors = model_instruction_document_errors(ROOT)
        self.assertEqual(errors, [], "\n".join(errors))

    def test_historical_legacy_path_note_is_accepted(self):
        texts = [
            f"Add the variant to `DeviceModel` in `{SHARED_MODEL_PATH}`.\n"
            f"On the pinned revision the enum previously lived in `{LEGACY_MODEL_PATH}`.",
            f"Add the variant to `DeviceModel` in `{SHARED_MODEL_PATH}`.\n"
            f"The old location was `{LEGACY_MODEL_PATH}`.",
            f"Add the variant to `DeviceModel` in `{SHARED_MODEL_PATH}`.\n"
            f"На закреплённой ревизии `7e90bb78` enum находился в `{LEGACY_MODEL_PATH}`.",
        ]
        for text in texts:
            with self.subTest(text=text):
                self.assertEqual(device_model_documentation_errors(text), [])

    def test_legacy_adapter_reference_is_accepted(self):
        text = (
            f"Add the variant to `DeviceModel` in `{SHARED_MODEL_PATH}`.\n"
            "Add match arms in `device_registry` and `demo_device_registry`.\n"
            f"The `device_registry` and `demo_device_registry` functions live in `{LEGACY_MODEL_PATH}`."
        )
        self.assertEqual(device_model_documentation_errors(text), [])

    def test_outdated_model_instructions_are_rejected(self):
        outdated_lines = [
            f"- Add the variant to `DeviceModel` in `{LEGACY_MODEL_PATH}`.",
            f"1. Add the device model to the `DeviceModel` enum in `{LEGACY_MODEL_PATH}` "
            "and its name to `lib/i18n/en/openscq30-lib.ftl`",
        ]
        for line in outdated_lines:
            with self.subTest(line=line):
                text = f"Shared catalog: `{SHARED_MODEL_PATH}`.\n{line}\n"
                errors = device_model_documentation_errors(text)
                self.assertTrue(errors, "outdated instruction was accepted")
                self.assertIn(f":2 references {LEGACY_MODEL_PATH}", errors[0])

    def test_historical_word_bypasses_are_rejected(self):
        bypass_lines = [
            f"- Add the variant to `DeviceModel` in `{LEGACY_MODEL_PATH}` "
            "and match arms in `device_registry`.",
            f"- Добавьте вариант в `DeviceModel` в `{LEGACY_MODEL_PATH}` для прежнего слоя.",
            f"- Добавьте вариант в DeviceModel в {LEGACY_MODEL_PATH} (прежний путь).",
            f"- Add the variant to DeviceModel in {LEGACY_MODEL_PATH}, previously also used here.",
            f"- Добавьте вариант в `DeviceModel` в `{LEGACY_MODEL_PATH}` (ранее так и было).",
            f"- Add the variant to `DeviceModel` in `{LEGACY_MODEL_PATH}` used to define devices.",
            f"- Добавьте вариант в `DeviceModel` в `{LEGACY_MODEL_PATH}` (исходный файл).",
            f"- Add the variant to `DeviceModel` in `{LEGACY_MODEL_PATH}`; the old enum lived in another file.",
            f"- Register the new model in `{LEGACY_MODEL_PATH}` and `device_registry`.",
            f"Edit `DeviceModel` in `{LEGACY_MODEL_PATH}`; the old enum lived in another file.",
            f"New models are added by editing `{LEGACY_MODEL_PATH}` and `device_registry`.",
            f"1) Add the model to `{LEGACY_MODEL_PATH}` and `device_registry`.",
            f"- Создайте модель в `{LEGACY_MODEL_PATH}` и `device_registry`.",
            f"- Добавить модель в `{LEGACY_MODEL_PATH}` и `device_registry`.",
            f"**Add** the model to `{LEGACY_MODEL_PATH}` and `device_registry`.",
            f"### Add the model to `{LEGACY_MODEL_PATH}` and `device_registry`.",
        ]
        for line in bypass_lines:
            with self.subTest(line=line):
                text = f"Shared catalog: `{SHARED_MODEL_PATH}`.\n{line}\n"
                errors = device_model_documentation_errors(text)
                self.assertTrue(errors, "bypass instruction was accepted")
                self.assertIn(f":2 references {LEGACY_MODEL_PATH}", errors[0])
        wrapped = (
            f"Add the variant to `DeviceModel` in\n"
            f"`{LEGACY_MODEL_PATH}` along with `device_registry`."
        )
        with self.subTest(line=wrapped):
            text = f"Shared catalog: `{SHARED_MODEL_PATH}`.\n{wrapped}\n"
            errors = device_model_documentation_errors(text)
            self.assertTrue(errors, "wrapped bypass instruction was accepted")
            self.assertIn(f":3 references {LEGACY_MODEL_PATH}", errors[0])

    def test_marker_in_another_clause_does_not_exempt_the_legacy_path(self):
        texts = [
            f"Shared catalog: `{SHARED_MODEL_PATH}`.\n"
            f"Add the variant to `DeviceModel` in `{LEGACY_MODEL_PATH}`. "
            "The old enum lived in another file.",
            f"Shared catalog: `{SHARED_MODEL_PATH}`.\n"
            f"Add the variant to `DeviceModel` in `{LEGACY_MODEL_PATH}` "
            "and `device_registry`; the old enum lived in another file.",
            f"Shared catalog: `{SHARED_MODEL_PATH}`.\n"
            f"The `DeviceModel` enum changed in `{LEGACY_MODEL_PATH}`. "
            "It lived in another file before.",
        ]
        for text in texts:
            with self.subTest(text=text):
                errors = device_model_documentation_errors(text)
                self.assertTrue(errors, "cross-clause marker exempted the legacy path")
                self.assertIn(f":2 references {LEGACY_MODEL_PATH}", errors[0])

    def test_legitimate_wrapped_and_separate_sentence_notes_are_accepted(self):
        texts = [
            f"Shared catalog: `{SHARED_MODEL_PATH}`.\n"
            f"Add the variant to `DeviceModel` in\n`{SHARED_MODEL_PATH}`.",
            f"Shared catalog: `{SHARED_MODEL_PATH}`.\n"
            f"On the pinned revision the enum\nlived in `{LEGACY_MODEL_PATH}`.",
            f"Add the variant to `DeviceModel` in `{SHARED_MODEL_PATH}`. "
            f"The old enum lived in `{LEGACY_MODEL_PATH}`.",
            f"Add the variant to `DeviceModel` in `{SHARED_MODEL_PATH}`. "
            f"The old location was `{LEGACY_MODEL_PATH}`.",
            f"Shared catalog: `{SHARED_MODEL_PATH}`.\n"
            f"The `device_registry` and `demo_device_registry`\n"
            f"functions live in `{LEGACY_MODEL_PATH}`.",
            f"Shared catalog: `{SHARED_MODEL_PATH}`.\n"
            f"- Match arms go in `device_registry` and `demo_device_registry` in `{LEGACY_MODEL_PATH}`.",
            f"Shared catalog: `{SHARED_MODEL_PATH}`.\n"
            f"2. Match arms for the new device go in `device_registry` and "
            f"`demo_device_registry` in `{LEGACY_MODEL_PATH}`",
            f"[`DeviceModel`](../{SHARED_MODEL_PATH}); "
            f"на закреплённой ревизии `7e90bb78` enum находился в `{LEGACY_MODEL_PATH}`.",
        ]
        for text in texts:
            with self.subTest(text=text):
                self.assertEqual(device_model_documentation_errors(text), [])

    def test_catalog_terms_do_not_match_the_legacy_path_identifier(self):
        self.assertIsNone(CATALOG_TERMS.search(LEGACY_MODEL_PATH))
        self.assertIsNone(CATALOG_TERMS.search("device_model"))
        for term in ("model", "models", "модель", "модели"):
            with self.subTest(term=term):
                self.assertIsNotNone(CATALOG_TERMS.search(term))

    def test_missing_shared_catalog_reference_is_rejected(self):
        text = f"Use `{LEGACY_MODEL_PATH}` for `device_registry`."
        errors = device_model_documentation_errors(text)
        self.assertEqual(
            errors,
            [f"document does not reference {SHARED_MODEL_PATH}"],
        )
