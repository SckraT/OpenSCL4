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
# Names and location phrases that denote the legacy adapter layer: the
# `device_registry`/`demo_device_registry` symbols, `legacy adapter(s)`,
# `(legacy) compatibility adapter(s)`/`(legacy) compatibility layer(s)`, and
# bare `adapter(s)` only when the clause states where it lives (`lives/live in`,
# `resides/reside in`, `is/are in`, `is/are defined/implemented/located in`,
# `can be found in`, optionally with `functions`/`module` as its subject).
# A marker before the legacy path makes the clause describe the adapter; a
# marker only after the path does not.
ADAPTER_MARKERS = re.compile(
    r"\b(?:"
    r"device_registry|demo_device_registry|"
    r"legacy\s+adapters?|"
    r"(?:legacy\s+)?compatibility\s+(?:adapters?|layers?)|"
    r"adapters?\s+(?:(?:functions?|modules?)\s+)?(?:lives?|resides?)\s+in|"
    r"adapters?\s+(?:(?:functions?|modules?)\s+)?(?:"
    r"(?:is|are)\s+in|"
    r"(?:is|are)\s+(?:defined|implemented|located)\s+in|"
    r"can\s+be\s+found\s+in)"
    r")\b",
    re.IGNORECASE,
)
CATALOG_TERMS = re.compile(
    r"\b(?:DeviceModel|enum|variants?|models?|вариант\w*|модел\w*)\b",
    re.IGNORECASE,
)
# Imperative and prescriptive forms are rejected even next to a historical phrase.
STRONG_INSTRUCTION = re.compile(
    r"\b(?:"
    r"add|edit|create|register|update|modify|insert|append|declare|define|extend|implement|"
    r"should\s+be\s+added|must\s+be\s+added|to\s+be\s+added|"
    r"by\s+editing|by\s+adding|by\s+registering|"
    r"добавить|добавлять|добавьте|создать|создайте|создавать|"
    r"зарегистрировать|зарегистрируйте|регистрировать|изменить|измените|обновить|обновите|"
    r"внести|внесите|прописать|пропишите|указать|укажите|объявить|объявите|"
    r"определить|определите|реализовать|реализуйте|расширить|расширьте|"
    r"нужно\s+добавить|необходимо\s+добавить|"
    r"должен\s+быть\s+добавлен|должна\s+быть\s+добавлена|должно\s+быть\s+добавлено|"
    r"должны\s+быть\s+добавлены"
    r")\b",
    re.IGNORECASE,
)
# Third-person, participle and Russian passive forms are treated as instructions
# unless the clause describes the legacy adapter before the legacy path.
SECONDARY_INSTRUCTION = re.compile(
    r"\b(?:"
    r"adds|adding|added|edits|editing|edited|creates|creating|created|"
    r"registers|registering|registered|updates|updating|updated|"
    r"modifies|modifying|modified|inserts|inserting|inserted|"
    r"appends|appending|appended|declares|declaring|declared|"
    r"defines|defining|defined|extends|extending|extended|"
    r"implements|implementing|implemented|"
    r"добавляется|добавляются|добавлялось|добавлялись|добавлен|добавлена|добавлено|добавлены|"
    r"созда[её]тся|созда[её]ются|создавался|создавалась|создавалось|создавались|"
    r"создан|создана|создано|созданы|"
    r"регистрируется|регистрируются|зарегистрирован|зарегистрирована|зарегистрировано|"
    r"зарегистрированы|"
    r"изменяется|изменяются|измен[её]н|изменена|изменено|изменены|"
    r"обновляется|обновляются|обновл[её]н|обновлена|обновлено|обновлены|"
    r"определяется|определяются|определ[её]н|определена|определено|определены|"
    r"зада[её]тся|зада[её]ются|задан|задана|задано|заданы|"
    r"меняется|меняются|"
    r"реализуется|реализуются|реализован|реализована|реализовано|реализованы|"
    r"расширяется|расширяются|расширен|расширена|расширено|расширены|"
    r"вносится|вносятся|внес[её]н|внесена|внесено|внесены|"
    r"указывается|указываются|указан|указана|указано|указаны|"
    r"объявляется|объявляются|объявлен|объявлена|объявлено|объявлены|"
    r"прописывается|прописываются|прописан|прописана|прописано|прописаны"
    r")\b",
    re.IGNORECASE,
)
# Past events such as "was added in 2024" or "New models were added in ..." are
# accepted as historical statements; this is an intentional boundary of the guard.
PAST_EVENT_MARKERS = re.compile(
    r"\b(?:"
    r"was\s+added\s+in|"
    r"were\s+added\s+in|"
    r"был\s+добавлен\s+в|была\s+добавлена\s+в|было\s+добавлено\s+в|были\s+добавлены\s+в"
    r")\b",
    re.IGNORECASE,
)
# Only an explicit statement about a former location is accepted next to the
# legacy path; bare words such as "previously" or "прежний" are not enough.
EXPLICIT_HISTORICAL_MARKERS = re.compile(
    r"\b(?:"
    r"lived\s+in|"
    r"used\s+to\s+live\s+in|"
    r"was\s+located\s+in|"
    r"were\s+located\s+in|"
    r"moved\s+from|"
    r"(?:old|original)\s+location\s+(?:was|is)|"
    r"находился\s+в|находилась\s+в|располагался\s+в|располагалась\s+в|"
    r"был\s+расположен\s+в|была\s+расположена\s+в|было\s+расположено\s+в|"
    r"были\s+расположены\s+в"
    r")\b",
    re.IGNORECASE,
)
LEADING_MARKDOWN = re.compile(r"^\s*(?:#{1,6}\s+|(?:[-*+]|\d+[.)]|\(\d+\))\s+)")
QUOTE_PREFIX = re.compile(r"^\s*>\s?")
UNDERSCORE_MARKDOWN = re.compile(r"(?<!\w)_|_(?!\w)")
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
    line = line.replace("**", "").replace("__", "").replace("`", "")
    line = line.replace("*", "")
    return UNDERSCORE_MARKDOWN.sub("", line)


def iter_clauses(text: str):
    # Heading or colon-introduced instruction context is merged into the next
    # block only; later blocks keep their own block token.
    blocks = []
    current_entries = []
    pending = False
    in_fence = False
    in_quote = False

    def block_plain_text():
        return " ".join(line for _, line in current_entries)

    def flush():
        nonlocal current_entries, pending, in_quote
        if current_entries:
            blocks.append(current_entries)
        current_entries = []
        pending = False
        in_quote = False

    for number, raw_line in enumerate(text.splitlines(), start=1):
        if FENCE_START.match(raw_line):
            if in_fence:
                flush()
                in_fence = False
            else:
                colon_context = bool(current_entries) and block_plain_text().rstrip().endswith(":")
                if not (pending or colon_context):
                    flush()
                pending = False
                in_fence = True
            continue
        if in_fence:
            current_entries.append((number, raw_line))
            continue
        if QUOTE_START.match(raw_line):
            if not in_quote:
                flush()
                in_quote = True
            quote_line = QUOTE_PREFIX.sub("", raw_line, count=1)
            current_entries.append((number, normalize_markdown_line(quote_line)))
            continue
        if in_quote:
            flush()
        if not raw_line.strip():
            if pending:
                continue
            if current_entries and block_plain_text().rstrip().endswith(":"):
                pending = True
                continue
            flush()
            continue
        if (
            not pending
            and current_entries
            and block_plain_text().rstrip().endswith(":")
        ):
            pending = True
        is_heading = bool(HEADING_START.match(raw_line))
        is_list = bool(LIST_ITEM_START.match(raw_line))
        is_table = bool(TABLE_ROW_START.match(raw_line))
        if is_table:
            flush()
            blocks.append([(number, normalize_markdown_line(raw_line))])
            continue
        if is_heading:
            flush()
            pending = True
            current_entries.append((number, normalize_markdown_line(raw_line)))
            continue
        if is_list and not pending:
            flush()
            current_entries.append((number, normalize_markdown_line(raw_line)))
            continue
        if not current_entries:
            current_entries = [(number, normalize_markdown_line(raw_line))]
        else:
            current_entries.append((number, normalize_markdown_line(raw_line)))
        if pending:
            pending = False
    flush()

    clauses = []
    for block_id, entries in enumerate(blocks, start=1):
        block_token = ("block", block_id)
        chars = []
        line_numbers = []
        for number, line in entries:
            if chars:
                chars.append(" ")
                line_numbers.append(number)
            for char in line:
                chars.append(char)
                line_numbers.append(number)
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
                    clauses.append(
                        (clause_text, line_numbers[start:index + 1], block_token)
                    )
                start = index + 1
        if start < len(chars):
            clause_text = "".join(chars[start:])
            if clause_text.strip():
                clauses.append((clause_text, line_numbers[start:], block_token))
    return clauses


# Rule for a clause that references the legacy path:
# 1. A strong imperative always fails, even with a historical or adapter phrase.
# 2. A secondary/passive form is accepted only as a past event, or as a
#    statement about the adapter (its marker appears before the legacy path in
#    the same clause) when no other clause in the block contributes an
#    instruction; otherwise it fails.
# 3. A past-event or explicit-historical statement is accepted.
# 4. Otherwise a clause inheriting an instruction from any other clause in the
#    same block (before or after it) fails, unless that other clause already
#    targets the shared catalog or the adapter.
# 5. Otherwise a clause with an adapter marker before the legacy path is
#    accepted.
# 6. Otherwise a clause with catalog terms fails; otherwise a clause that
#    mentions an adapter marker (even after the path) is accepted; anything
#    else fails.
def device_model_documentation_errors(text: str, name: str = "document") -> list[str]:
    errors = []
    if SHARED_MODEL_PATH not in text:
        errors.append(f"{name} does not reference {SHARED_MODEL_PATH}")
    clauses = list(iter_clauses(text))
    for index, (clause, clause_lines, block_token) in enumerate(clauses):
        legacy_index = clause.find(LEGACY_MODEL_PATH)
        if legacy_index == -1:
            continue
        number = clause_lines[legacy_index]
        snippet = clause.strip()
        line_set = set(clause_lines)
        inherited_instruction = False
        for other_index, (other, other_lines, other_token) in enumerate(clauses):
            if other_index == index:
                continue
            shares_context = other_token == block_token or bool(
                line_set & set(other_lines)
            )
            if not shares_context:
                continue
            if not (
                STRONG_INSTRUCTION.search(other)
                or SECONDARY_INSTRUCTION.search(other)
            ):
                continue
            # Inheritance is block-wide and independent of clause order: any
            # instruction in the same block counts, except instructions already
            # scoped to the shared catalog or the legacy adapter.
            if SHARED_MODEL_PATH in other or ADAPTER_MARKERS.search(other):
                continue
            inherited_instruction = True
            break
        adapter_matches = list(ADAPTER_MARKERS.finditer(clause))
        adapter_before = any(
            match.start() < legacy_index for match in adapter_matches
        )
        adapter_any = bool(adapter_matches)
        if STRONG_INSTRUCTION.search(clause):
            errors.append(
                f"{name}:{number} references {LEGACY_MODEL_PATH} in an imperative model "
                f"instruction: {snippet}"
            )
            continue
        if SECONDARY_INSTRUCTION.search(clause):
            if PAST_EVENT_MARKERS.search(clause) or (
                adapter_before and not inherited_instruction
            ):
                continue
            errors.append(
                f"{name}:{number} references {LEGACY_MODEL_PATH} in an instructional model "
                f"statement: {snippet}"
            )
            continue
        if PAST_EVENT_MARKERS.search(clause) or EXPLICIT_HISTORICAL_MARKERS.search(clause):
            continue
        if inherited_instruction:
            errors.append(
                f"{name}:{number} references {LEGACY_MODEL_PATH} in an instruction "
                f"context: {snippet}"
            )
            continue
        if adapter_before:
            continue
        if CATALOG_TERMS.search(clause):
            errors.append(
                f"{name}:{number} references {LEGACY_MODEL_PATH} in a model instruction "
                f"without an explicit historical marker: {snippet}"
            )
            continue
        if adapter_any:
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

    def test_cross_sentence_passive_and_markdown_bypasses_are_rejected(self):
        bypass_lines = [
            f"Add a new model. The `device_registry` functions live in `{LEGACY_MODEL_PATH}`.",
            f"Add a new model. The file is `{LEGACY_MODEL_PATH}` and `device_registry`.",
            f"Добавьте новую модель. Файл `{LEGACY_MODEL_PATH}` и `device_registry`.",
            f"Add a new model; the `device_registry` functions live in `{LEGACY_MODEL_PATH}`.",
            f"New devices are defined in `{LEGACY_MODEL_PATH}` and match arms in `device_registry`.",
            f"New models are defined in `{LEGACY_MODEL_PATH}`, where the old enum lived in earlier revisions.",
            f"Новые устройства определяются в `{LEGACY_MODEL_PATH}` и `device_registry`.",
            f"Новое значение должно быть добавлено в `{LEGACY_MODEL_PATH}` и `device_registry`.",
            f"_Add_ SoundcoreA9999 to `{LEGACY_MODEL_PATH}` and `device_registry`.",
            f"_Добавьте_ SoundcoreA9999 в `{LEGACY_MODEL_PATH}` и `device_registry`.",
            f"_Добавьте_ модель в `{LEGACY_MODEL_PATH}` и `device_registry`.",
        ]
        for line in bypass_lines:
            with self.subTest(line=line):
                text = f"Shared catalog: `{SHARED_MODEL_PATH}`.\n{line}\n"
                errors = device_model_documentation_errors(text)
                self.assertTrue(errors, "bypass instruction was accepted")
                self.assertIn(f":2 references {LEGACY_MODEL_PATH}", errors[0])

    def test_blockquote_and_block_boundary_bypasses_are_rejected(self):
        cases = [
            (
                f"> Add the variant to `DeviceModel` in\n"
                f"> `{LEGACY_MODEL_PATH}` and `device_registry`.",
                ":3 references",
            ),
            (
                f"Add the new model:\n\n- `{LEGACY_MODEL_PATH}` and `device_registry`.",
                ":4 references",
            ),
            (
                f"### Add a new SoundcoreA9999\n`{LEGACY_MODEL_PATH}` and `device_registry`.",
                ":3 references",
            ),
        ]
        for block, expected in cases:
            with self.subTest(text=block):
                text = f"Shared catalog: `{SHARED_MODEL_PATH}`.\n{block}\n"
                errors = device_model_documentation_errors(text)
                self.assertTrue(errors, "block boundary bypass was accepted")
                self.assertIn(f"{expected} {LEGACY_MODEL_PATH}", errors[0])

    def test_multiline_paragraph_and_fence_bypasses_are_rejected(self):
        cases = [
            (
                f"Shared catalog: `{SHARED_MODEL_PATH}`.\n"
                "Add a new model.\n"
                f"The `device_registry` functions live in `{LEGACY_MODEL_PATH}`.",
                ":3 references",
            ),
            (
                f"Shared catalog: `{SHARED_MODEL_PATH}`.\n"
                "- Add a new model.\n"
                f"  The `device_registry` functions live in `{LEGACY_MODEL_PATH}`.",
                ":3 references",
            ),
            (
                f"Shared catalog: `{SHARED_MODEL_PATH}`.\n"
                "Add the variant to `DeviceModel` in:\n"
                "```\n"
                f"// `{LEGACY_MODEL_PATH}` `demo_device_registry`\n"
                "```",
                ":4 references",
            ),
            (
                f"Shared catalog: `{SHARED_MODEL_PATH}`.\n"
                f"The `device_registry` functions live in `{LEGACY_MODEL_PATH}`.\n"
                "Add a new model.",
                ":2 references",
            ),
            (
                f"Shared catalog: `{SHARED_MODEL_PATH}`.\n"
                f"- The `device_registry` functions live in `{LEGACY_MODEL_PATH}`.\n"
                "  Add a new model.",
                ":2 references",
            ),
            (
                f"Shared catalog: `{SHARED_MODEL_PATH}`.\n"
                f"The `device_registry` functions live in `{LEGACY_MODEL_PATH}`.\n"
                "Добавьте новую модель.",
                ":2 references",
            ),
            (
                f"Shared catalog: `{SHARED_MODEL_PATH}`.\n"
                f"The `device_registry` functions live in `{LEGACY_MODEL_PATH}`;"
                " add a new model.",
                ":2 references",
            ),
            (
                f"Shared catalog: `{SHARED_MODEL_PATH}`.\n"
                f"The `device_registry` functions live in `{LEGACY_MODEL_PATH}`.\n"
                "New models are defined in the service.",
                ":2 references",
            ),
        ]
        for text, expected in cases:
            with self.subTest(text=text):
                errors = device_model_documentation_errors(text)
                self.assertTrue(errors, "multiline bypass was accepted")
                self.assertIn(f"{expected} {LEGACY_MODEL_PATH}", errors[0])

    def test_past_event_and_block_context_boundaries_are_intentional(self):
        texts = [
            f"Shared catalog: `{SHARED_MODEL_PATH}`.\n"
            f"New models were added in `{LEGACY_MODEL_PATH}` and `device_registry`.",
            f"Shared catalog: `{SHARED_MODEL_PATH}`.\n"
            f"Новые модели были добавлены в `{LEGACY_MODEL_PATH}` и `device_registry`.",
            f"Shared catalog: `{SHARED_MODEL_PATH}`.\n"
            "### Add a new SoundcoreA9999\n\n"
            f"Add the variant to `DeviceModel` in `{SHARED_MODEL_PATH}`.\n\n"
            f"The `device_registry` functions live in `{LEGACY_MODEL_PATH}`.",
            f"Shared catalog: `{SHARED_MODEL_PATH}`.\n\n"
            "Add the new model:\n\n"
            f"- Add the variant to `DeviceModel` in `{SHARED_MODEL_PATH}`.\n\n"
            f"- The `device_registry` functions live in `{LEGACY_MODEL_PATH}`.",
        ]
        for text in texts:
            with self.subTest(text=text):
                self.assertEqual(device_model_documentation_errors(text), [])

    def test_adapter_history_and_descriptive_statements_are_accepted(self):
        texts = [
            f"The `device_registry` adapter in `{LEGACY_MODEL_PATH}` creates drivers.",
            f"The `device_registry` adapter in `{LEGACY_MODEL_PATH}` was added before the split.",
            f"The legacy adapter in `{LEGACY_MODEL_PATH}` creates drivers.",
            f"The legacy adapter in `{LEGACY_MODEL_PATH}` was added before the split.",
            f"The compatibility adapter lives in `{LEGACY_MODEL_PATH}`.",
            f"The compatibility adapters live in `{LEGACY_MODEL_PATH}`.",
            f"The compatibility layer lives in `{LEGACY_MODEL_PATH}`.",
            f"The legacy compatibility adapter lives in `{LEGACY_MODEL_PATH}`.",
            f"The legacy compatibility layer lives in `{LEGACY_MODEL_PATH}`.",
            f"The adapter lives in `{LEGACY_MODEL_PATH}`.",
            f"The adapters live in `{LEGACY_MODEL_PATH}`.",
            f"The adapter functions live in `{LEGACY_MODEL_PATH}`.",
            f"The adapter module resides in `{LEGACY_MODEL_PATH}`.",
            f"The adapter is in `{LEGACY_MODEL_PATH}`.",
            f"The adapter functions are in `{LEGACY_MODEL_PATH}`.",
            f"The adapter is defined in `{LEGACY_MODEL_PATH}`.",
            f"The adapter is implemented in `{LEGACY_MODEL_PATH}`.",
            f"The adapter is located in `{LEGACY_MODEL_PATH}`.",
            f"The adapter can be found in `{LEGACY_MODEL_PATH}`.",
            f"The compatibility adapter that builds the old device registry lives in `{LEGACY_MODEL_PATH}`.",
            f"Match arms for the new model go in `device_registry` in `{LEGACY_MODEL_PATH}`.",
            f"The enum used to live in `{LEGACY_MODEL_PATH}`.",
            f"The enum was added in `{LEGACY_MODEL_PATH}` in 2024",
            f"Enum был расположен в `{LEGACY_MODEL_PATH}`",
        ]
        for line in texts:
            with self.subTest(line=line):
                text = f"Shared catalog: `{SHARED_MODEL_PATH}`.\n{line}\n"
                self.assertEqual(device_model_documentation_errors(text), [])

    def test_adapter_synonym_markers_do_not_exempt_instructions(self):
        cases = [
            (
                "Add the new model to the compatibility adapter in "
                f"`{LEGACY_MODEL_PATH}`.",
                ":2 references",
                "imperative model instruction",
            ),
            (
                "Add the variant to `DeviceModel` in the legacy compatibility layer in "
                f"`{LEGACY_MODEL_PATH}`.",
                ":2 references",
                "imperative model instruction",
            ),
            (
                f"Add a new model.\nThe compatibility adapter lives in `{LEGACY_MODEL_PATH}`.",
                ":3 references",
                "instruction context",
            ),
            (
                f"Add a new model.\nThe adapter lives in `{LEGACY_MODEL_PATH}`.",
                ":3 references",
                "instruction context",
            ),
            (
                f"Add a new model.\nThe legacy compatibility layer lives in `{LEGACY_MODEL_PATH}`.",
                ":3 references",
                "instruction context",
            ),
            (
                f"The adapter lives in `{LEGACY_MODEL_PATH}`.\nAdd a new model.",
                ":2 references",
                "instruction context",
            ),
        ]
        for block, expected_line, expected_kind in cases:
            with self.subTest(block=block):
                text = f"Shared catalog: `{SHARED_MODEL_PATH}`.\n{block}\n"
                errors = device_model_documentation_errors(text)
                self.assertTrue(errors, "instruction with adapter synonym was accepted")
                self.assertIn(
                    f"{expected_line} {LEGACY_MODEL_PATH} in an {expected_kind}",
                    errors[0],
                )

    def test_missing_shared_catalog_reference_is_rejected(self):
        text = f"Use `{LEGACY_MODEL_PATH}` for `device_registry`."
        errors = device_model_documentation_errors(text)
        self.assertEqual(
            errors,
            [f"document does not reference {SHARED_MODEL_PATH}"],
        )
