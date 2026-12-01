import json
import re
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
MATRIX_PATH = ROOT / "docs/model-parity-1.2.json"
DOCUMENTATION_PATH = ROOT / "docs/model-parity-1.2.md"

# The guide keeps the allowed `result` values in one dictionary; this test keeps
# the JSON and the prose in sync in both directions.
VOCABULARY_HEADING = "### Словарь `result`"
VOCABULARY_ENTRY = re.compile(r"^- `([a-z][A-Za-z0-9]*)` — (.+)$")
RESULT_NAME = re.compile(r"^[a-z][A-Za-z0-9]*$")


def result_values(matrix):
    """Map every `result` value in the matrix to an example path.

    Walks all keys: top-level operations, `operationVariants` and the per-model
    `coreCoverage` entries all report the same field.
    """
    values = {}

    def walk(node, path):
        if isinstance(node, dict):
            for key, value in node.items():
                child = f"{path}.{key}" if path else key
                if key == "result":
                    if not isinstance(value, str) or not RESULT_NAME.fullmatch(value):
                        raise AssertionError(
                            f"{child}: unknown result spelling {value!r}"
                        )
                    values.setdefault(value, []).append(child)
                walk(value, child)
        elif isinstance(node, list):
            for index, value in enumerate(node):
                walk(value, f"{path}[{index}]")

    walk(matrix, "")
    return values


def documented_values(markdown):
    """Read the `result` dictionary from the guide, one entry per value."""
    lines = markdown.splitlines()
    if VOCABULARY_HEADING not in lines:
        raise AssertionError(
            f"model-parity-1.2.md has no {VOCABULARY_HEADING!r} section"
        )
    start = lines.index(VOCABULARY_HEADING) + 1
    end = next(
        (index for index in range(start, len(lines)) if lines[index].startswith("#")),
        len(lines),
    )
    documented = {}
    for line in lines[start:end]:
        match = VOCABULARY_ENTRY.fullmatch(line)
        if match:
            value, definition = match.groups()
            if value in documented:
                raise AssertionError(
                    f"{VOCABULARY_HEADING}: `{value}` is defined twice"
                )
            documented[value] = definition
    return documented


class ParityVocabularyTest(unittest.TestCase):
    def test_every_result_value_is_documented(self):
        matrix = json.loads(MATRIX_PATH.read_text(encoding="utf-8"))
        used = result_values(matrix)
        documented = documented_values(DOCUMENTATION_PATH.read_text(encoding="utf-8"))
        self.assertEqual(
            {},
            {
                value: paths[0]
                for value, paths in used.items()
                if value not in documented
            },
            "Every `result` in the matrix must use a value from the guide's vocabulary",
        )

    def test_the_documented_vocabulary_is_exactly_the_used_one(self):
        matrix = json.loads(MATRIX_PATH.read_text(encoding="utf-8"))
        used = result_values(matrix)
        documented = documented_values(DOCUMENTATION_PATH.read_text(encoding="utf-8"))
        self.assertEqual(
            sorted(documented),
            sorted(used),
            "The guide's `result` vocabulary must list exactly the values in the matrix",
        )

    def test_every_documented_value_has_a_definition(self):
        documented = documented_values(DOCUMENTATION_PATH.read_text(encoding="utf-8"))
        for value, definition in documented.items():
            with self.subTest(value=value):
                self.assertGreater(len(definition.split()), 2, definition)
