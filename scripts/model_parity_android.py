#!/usr/bin/env python3
"""Check the Android model × operation × call-site parity inventory (#421).

The inventory lives in ``docs/model-parity-android.json``.  It records what
stock Android (the legacy ``OpenScq30Session`` path) does for each of the 40
registry codes and what the modular path must produce in its place.  Every row
is keyed by ``model + operation + callSite``; its capabilities must cover the
registry's ``demoSettings`` for that model exactly, so removing a model, a row
or one capability from a row fails the gate.

Two acceptance modes:

* ``--check`` is the A0 mode: a structurally valid inventory is green, and a
  tracked ``gap`` (with a declared ticket and a reason) is allowed.
* ``--check --strict`` is the A6 mode from #431: only ``verified`` and
  owner-approved ``exception`` rows are accepted, every other status blocks.

Both modes fail with exit code 2 on a broken document (bad schema, a duplicate
key, a missing capability, an unresolved reference, an undeclared or stale
exception, ...), so a malformed inventory can never look green.  ``--report``
prints the current state and exits 0 for a structurally valid document.

Usage::

    python scripts/model_parity_android.py --report
    python scripts/model_parity_android.py --report --json
    python scripts/model_parity_android.py --check
    python scripts/model_parity_android.py --check --strict
"""

from __future__ import annotations

import argparse
import ast
import importlib.util
import json
import re
import sys
from collections import Counter, defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DATA_RELATIVE = "docs/model-parity-android.json"
REGISTRY_RELATIVE = "docs/model-parity-1.2.json"
SHARED_SURFACES_RELATIVE = "docs/model-parity-surfaces.json"
EXCEPTIONS_RELATIVE = "docs/model-parity-android-exceptions.md"
DOC_RELATIVE = "docs/model-parity-android.md"

SCHEMA_VERSION = 1
STATUSES = ("verified", "gap", "exception", "unknown")
FAILING_A0 = ("unknown",)
FAILING_A6 = ("gap", "unknown")
OPERATION_KINDS = ("read", "write", "system", "storage")
EVIDENCE_KINDS = ("matrix", "source", "test", "doc", "run", "fixture")
EXCEPTION_ID = re.compile(r"^AEXC-\d{3}$")
TICKET = re.compile(r"^#\d+$")
COMMIT_SHA = re.compile(r"^[0-9a-f]{40}$")
OWNER_DECISION_ID = re.compile(r"^OD-\d{3}$")
OWNER_DECISION_REF = re.compile(
    r"^https://github\.com/SckraT/OpenSCL4/(?:issues|pull)/\d+"
    r"#(?:issuecomment-\d+|discussion_r\d+)$"
)
DECIDED_AT = re.compile(r"^\d{4}-\d{2}-\d{2}$")
RUN_EVIDENCE_PATH = re.compile(
    r"^docs/evidence/[A-Za-z0-9._/-]+(?:-checks\.txt|-uia\.txt|-gate-windows\.txt|\.log)$"
)
RUN_EVIDENCE_ANCHOR = re.compile(r"^(?:PASS|FAIL)(?:\([^)]*\))? ")
MAC_LITERAL = re.compile(r"(?<![0-9A-Fa-f:])(?:[0-9A-Fa-f]{2}:){5}[0-9A-Fa-f]{2}(?![0-9A-Fa-f:])")
TEST_LANGUAGES = {".rs": "rust", ".kt": "kotlin", ".py": "python"}
RUST_TEST_ATTRIBUTE = re.compile(
    r"#\[\s*(?:[A-Za-z_][A-Za-z0-9_]*::)*(?:test|rstest)\b"
)
RUST_TEST_FN = re.compile(
    r"\s*(?:pub(?:\s*\([^)]*\))?\s+)?(?:default\s+)?(?:const\s+)?(?:async\s+)?"
    r"(?:unsafe\s+)?(?:extern\s+)?fn\s+([A-Za-z_][A-Za-z0-9_]*)\s*[<(]"
)
KOTLIN_TEST_ANNOTATION = re.compile(r"@(?:[A-Za-z_][A-Za-z0-9_]*\.)*Test\b")
KOTLIN_TEST_FN = re.compile(
    r"fun\s+(?:<[^>{}()]*>\s*)?(?:`([^`\n]+)`|([A-Za-z_][A-Za-z0-9_]*))\s*\("
)
KOTLIN_MODIFIERS = {
    "public",
    "private",
    "internal",
    "protected",
    "open",
    "final",
    "abstract",
    "override",
    "suspend",
    "inline",
    "operator",
    "infix",
    "tailrec",
    "external",
    "actual",
    "expect",
    "const",
}

# Fixed vocabulary.  The data file repeats these ids and kinds; the gate checks
# that they agree so an operation cannot silently change meaning or disappear.
MODEL_OPERATIONS = {
    "read-settings": "read",
    "write-settings": "write",
    "read-settings-notification": "read",
    "read-settings-widget": "read",
}
MODEL_OPERATION_CALLSITES = {
    "read-settings": "device-settings-read",
    "write-settings": "device-settings-write",
    "read-settings-notification": "notification",
    "read-settings-widget": "widget",
}
APPLICATION_OPERATIONS = {
    "quick-preset.activate": "write",
    "quick-preset.save": "write",
    "quick-preset.delete": "write",
    "quick-preset.toggle-field": "write",
    "quick-preset.load-current": "write",
    "quick-preset.slot-config": "storage",
    "featured-setting.slot-config": "storage",
    "featured-setting.read": "read",
    "widget.read": "read",
    "widget.write": "write",
    "widget.config": "storage",
    "ldac-tile.read": "read",
    "ldac-tile.write": "write",
    "local-profile.import": "write",
    "local-profile.export": "read",
    "local-profile.legacy-migrate": "write",
    "local-profile.storage": "storage",
    "profiles.migration": "storage",
    "device.list": "system",
    "device.pair": "system",
    "device.unpair": "system",
    "device.connect": "system",
    "device.disconnect": "system",
    "device.recovery": "system",
    "autoconnect.reconcile": "system",
    "autoconnect.presence": "system",
    "storage.paired-devices": "storage",
    "storage.quick-presets": "storage",
    "storage.equalizer-profiles": "storage",
    "storage.preferences": "storage",
    "storage.whats-new": "storage",
    "storage.widget-state": "storage",
    "storage.profile-backup": "storage",
}

# Application-level rows are model-independent.  Like the Desktop gate's
# application inventory this list is fixed: deleting one of these rows, or
# adding an unlisted one, is an error.
APPLICATION_ROWS = (
    ("quick-preset.activate", "device-settings-manager"),
    ("quick-preset.activate", "notification-action"),
    ("quick-preset.save", "device-settings-manager"),
    ("quick-preset.delete", "device-settings-manager"),
    ("quick-preset.toggle-field", "device-settings-manager"),
    ("quick-preset.load-current", "open-scq30-root"),
    ("quick-preset.slot-config", "device-settings-manager"),
    ("featured-setting.slot-config", "device-settings-manager"),
    ("featured-setting.read", "notification"),
    ("widget.read", "widget"),
    ("widget.write", "widget"),
    ("widget.config", "widget-configuration"),
    ("ldac-tile.read", "ldac-tile"),
    ("ldac-tile.write", "ldac-tile"),
    ("local-profile.import", "equalizer-page"),
    ("local-profile.export", "equalizer-page"),
    ("local-profile.legacy-migrate", "device-settings-manager"),
    ("local-profile.storage", "room"),
    ("profiles.migration", "application-start"),
    ("device.list", "device-selection"),
    ("device.pair", "device-selection"),
    ("device.unpair", "root-view-model"),
    ("device.connect", "device-service"),
    ("device.disconnect", "device-service"),
    ("device.recovery", "device-service"),
    ("autoconnect.reconcile", "autoconnect-service"),
    ("autoconnect.presence", "autoconnect-presence"),
    ("storage.paired-devices", "open-scq30-session"),
    ("storage.quick-presets", "legacy-storage"),
    ("storage.equalizer-profiles", "legacy-storage"),
    ("storage.preferences", "preferences"),
    ("storage.whats-new", "whats-new-store"),
    ("storage.widget-state", "widget"),
    ("storage.profile-backup", "legacy-profile-migration"),
)

GATE_POLICY = {
    "a0": {
        "command": "python scripts/model_parity_android.py --check",
        "accepting": ["verified", "gap", "exception"],
        "blocking": list(FAILING_A0),
    },
    "a6": {
        "command": "python scripts/model_parity_android.py --check --strict",
        "accepting": ["verified", "exception"],
        "blocking": list(FAILING_A6),
    },
}

EXCEPTIONS_START = "<!-- android-parity-exceptions:start -->"
EXCEPTIONS_END = "<!-- android-parity-exceptions:end -->"
EXCEPTIONS_HEADER = (
    "id",
    "models",
    "capabilities",
    "operations",
    "call sites",
    "decision",
    "reason",
    "evidence",
)
ROW_FIELDS = {
    "operation",
    "callSite",
    "capabilities",
    "legacy",
    "legacySha",
    "availability",
    "values",
    "newPath",
    "status",
    "evidence",
    "gap",
    "exception",
    "capabilityExceptions",
}
APPLICATION_ROW_FIELDS = ROW_FIELDS - {"capabilities", "capabilityExceptions"}

class GateError(Exception):
    """A structurally unreadable document or registry."""


# -- test references -------------------------------------------------------


def _skip_balanced(text: str, start: int, opening: str, closing: str) -> int:
    """Returns the offset just after a balanced group, or the text length."""
    depth = 0
    index = start
    while index < len(text):
        if text[index] == opening:
            depth += 1
        elif text[index] == closing:
            depth -= 1
            if depth == 0:
                return index + 1
        index += 1
    return len(text)


def _mask_test_source(text: str, language: str) -> str:
    """Blanks comments and literals of a test source while keeping offsets.

    A `test:` reference has to resolve to a real declaration, never to a word
    that merely occurs in a comment, a doc line or a string literal.
    """
    chars = list(text)
    length = len(text)

    def blank(start: int, end: int) -> None:
        for position in range(start, min(end, length)):
            if chars[position] not in "\r\n":
                chars[position] = " "

    def block_comment_end(start: int) -> int:
        depth = 0
        index = start
        while index < length:
            if text.startswith("/*", index):
                depth += 1
                index += 2
            elif text.startswith("*/", index):
                depth -= 1
                index += 2
                if depth == 0:
                    return index
            else:
                index += 1
        return length

    index = 0
    while index < length:
        char = text[index]
        if text.startswith("//", index):
            end = text.find("\n", index)
            end = length if end == -1 else end
            blank(index, end)
            index = end
            continue
        if text.startswith("/*", index):
            end = block_comment_end(index)
            blank(index, end)
            index = end
            continue
        if language == "rust" and char in "rbc":
            raw = re.match(r"(?:b|c)?r(#*)\"", text[index:])
            if raw is not None and (
                index == 0 or not (text[index - 1].isalnum() or text[index - 1] == "_")
            ):
                closing = '"' + raw.group(1)
                end = text.find(closing, index + raw.end())
                end = length if end == -1 else end + len(closing)
                blank(index, end)
                index = end
                continue
        if language == "kotlin" and text.startswith('"""', index):
            end = text.find('"""', index + 3)
            end = length if end == -1 else end + 3
            blank(index, end)
            index = end
            continue
        if char in ('"', "'"):
            if language == "rust" and char == "'":
                literal = re.match(
                    r"'(?:\\(?:x[0-9A-Fa-f]{2}|u\{[0-9A-Fa-f]+\}|.)|[^'\\\n])'",
                    text[index:],
                )
                if literal is None:
                    index += 1
                    continue
                end = index + literal.end()
            else:
                end = index + 1
                while end < length:
                    if text[end] == "\\":
                        end += 2
                        continue
                    if text[end] == char:
                        end += 1
                        break
                    if text[end] in "\r\n":
                        break
                    end += 1
            blank(index, end)
            index = end
            continue
        index += 1
    return "".join(chars)


def _rust_test_names(text: str) -> set[str]:
    """Names of Rust functions that carry a literal `#[test]`/`#[tokio::test]`."""
    masked = _mask_test_source(text, "rust")
    names: set[str] = set()
    for attribute in RUST_TEST_ATTRIBUTE.finditer(masked):
        opening = masked.find("#[", attribute.start())
        end = _skip_balanced(masked, opening + 1, "[", "]")
        while True:
            while end < len(masked) and masked[end].isspace():
                end += 1
            if not masked.startswith("#[", end):
                break
            end = _skip_balanced(masked, end + 1, "[", "]")
        function = RUST_TEST_FN.match(masked, end)
        if function is not None:
            names.add(function.group(1))
    return names


def _kotlin_test_names(text: str) -> set[str]:
    """Names of Kotlin functions annotated with a JUnit-style `@Test`."""
    masked = _mask_test_source(text, "kotlin")
    names: set[str] = set()
    for annotation in KOTLIN_TEST_ANNOTATION.finditer(masked):
        end = annotation.end()
        while True:
            while end < len(masked) and masked[end].isspace():
                end += 1
            if end >= len(masked):
                break
            if masked[end] == "(":
                end = _skip_balanced(masked, end, "(", ")")
                continue
            if masked[end] == "@":
                other = re.match(r"@[A-Za-z_][A-Za-z0-9_.]*", masked[end:])
                if other is None:
                    break
                end += other.end()
                continue
            modifier = re.match(r"[A-Za-z_]+\b", masked[end:])
            if modifier is not None and modifier.group(0) in KOTLIN_MODIFIERS:
                end += modifier.end()
                continue
            break
        function = KOTLIN_TEST_FN.match(masked, end)
        if function is not None:
            names.add(function.group(1) or function.group(2))
    return names


def _python_test_names(text: str) -> tuple[set[str], dict[str, set[str]]]:
    """Top-level Python defs and `class -> methods` maps of a test module."""
    try:
        module = ast.parse(text)
    except SyntaxError:
        return set(), {}

    def functions(nodes: list[ast.stmt]) -> set[str]:
        return {
            node.name for node in nodes
            if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef))
        }

    # Local functions inside helpers and test methods are not discoverable.
    return functions(module.body), {
        cls.name: functions(cls.body) for cls in module.body if isinstance(cls, ast.ClassDef)
    }


def _is_test_source_path(path_text: str, language: str, text: str) -> bool:
    """Whether `path_text` belongs to the language's test source area."""
    parts = path_text.replace("\\", "/").split("/")
    name = parts[-1].rsplit("/", 1)[-1]
    directories = parts[:-1]
    if language == "rust":
        if "tests" in directories or name.endswith(("_test.rs", "_tests.rs")):
            return True
        return "#[cfg(test)]" in _mask_test_source(text, "rust")
    if language == "kotlin":
        return any(
            directories[index] == "src"
            and directories[index + 1] in ("test", "androidTest", "testFixtures")
            for index in range(len(directories) - 1)
        )
    if language == "python":
        return (
            "tests" in directories
            or "test" in directories
            or name.startswith("test_")
            or name.endswith("_test.py")
        )
    return False


# -- loading ---------------------------------------------------------------


def _root_of(path: Path) -> Path:
    for parent in path.parents:
        if (parent / "docs").is_dir() and (parent / "scripts").is_dir():
            return parent
    return path.parent


def load_json(path: Path) -> dict:
    try:
        with path.open(encoding="utf-8") as handle:
            value = json.load(handle)
    except OSError as error:
        raise GateError(f"cannot read {path.relative_to(_root_of(path))}: {error}") from error
    except json.JSONDecodeError as error:
        raise GateError(f"{path.relative_to(_root_of(path))} is not valid JSON: {error}") from error
    if not isinstance(value, dict):
        raise GateError(f"{path.relative_to(_root_of(path))} must be a JSON object")
    return value


def _split_scope(value: str, label: str) -> list[str] | None:
    value = value.strip()
    if value in ("all", "*"):
        return None
    items = [item.strip() for item in value.split(",") if item.strip()]
    if not items:
        raise GateError(f"{label}: scope {value!r} must be 'all' or a comma separated list")
    return items


def load_exceptions(path: Path) -> list[dict]:
    try:
        text = path.read_text(encoding="utf-8")
    except OSError as error:
        raise GateError(f"cannot read {path.name}: {error}") from error
    if EXCEPTIONS_START not in text or EXCEPTIONS_END not in text:
        raise GateError(f"{path.name} needs the {EXCEPTIONS_START} and {EXCEPTIONS_END} markers")
    block = text.split(EXCEPTIONS_START, 1)[1].split(EXCEPTIONS_END, 1)[0]
    rows: list[dict] = []
    header = None
    for line in block.splitlines():
        line = line.strip()
        if not line.startswith("|"):
            continue
        cells = [cell.strip() for cell in line.strip("|").split("|")]
        if header is None:
            if tuple(cell.lower() for cell in cells) != EXCEPTIONS_HEADER:
                raise GateError(
                    f"{path.name}: the exception table header must be "
                    + " | ".join(EXCEPTIONS_HEADER)
                )
            header = cells
            continue
        if all(set(cell) <= {"-", ":", " "} for cell in cells):
            continue
        if len(cells) != len(EXCEPTIONS_HEADER):
            raise GateError(f"{path.name}: exception row has {len(cells)} columns: {line}")
        row = dict(zip(EXCEPTIONS_HEADER, cells, strict=True))
        row["call_sites"] = row.pop("call sites")
        rows.append(row)
    return rows


def model_capabilities(matrix_model: dict) -> dict[str, str]:
    """Capability id -> group, from one registry model entry."""
    capabilities: dict[str, str] = {}
    demos = matrix_model.get("demoSettings", {})
    if not isinstance(demos, dict):
        raise GateError(f"{matrix_model.get('code')}: demoSettings must be an object")
    for group, ids in demos.items():
        if not isinstance(ids, list):
            raise GateError(f"{matrix_model.get('code')}: demoSettings.{group} must be a list")
        for capability in ids:
            if not isinstance(capability, str):
                raise GateError(
                    f"{matrix_model.get('code')}: demoSettings.{group} contains a non-string id"
                )
            capabilities[capability] = group
    return capabilities


def _cell_status(raw) -> tuple[str, str | None]:
    if isinstance(raw, str):
        return raw, None
    if isinstance(raw, dict):
        return raw.get("status"), raw.get("exception")
    raise GateError("a surface cell must be a status string or an object")


_CONTRACT_MODULE = None


def _contract_module():
    global _CONTRACT_MODULE
    if _CONTRACT_MODULE is None:
        script = Path(__file__).with_name("model_parity_android_contract.py")
        spec = importlib.util.spec_from_file_location(
            "model_parity_android_contract_fallback", script
        )
        module = importlib.util.module_from_spec(spec)
        sys.modules[spec.name] = module
        spec.loader.exec_module(module)
        _CONTRACT_MODULE = module
    return _CONTRACT_MODULE


class AndroidGate:
    """Loaded Android inventory, registry, shared surface matrix and exceptions."""

    def __init__(self, root: Path):
        self.root = Path(root)
        self.data_path = self.root / DATA_RELATIVE
        self.registry_path = self.root / REGISTRY_RELATIVE
        self.shared_surfaces_path = self.root / SHARED_SURFACES_RELATIVE
        self.exceptions_path = self.root / EXCEPTIONS_RELATIVE
        self.data = load_json(self.data_path)
        self.matrix = load_json(self.registry_path)
        self.shared = load_json(self.shared_surfaces_path)
        self.exceptions = load_exceptions(self.exceptions_path)
        self.errors: list[str] = []
        self._legacy_android_sources = None

    # -- public API -----------------------------------------------------

    def validate(self) -> list[str]:
        self.errors = []
        self._legacy_android_sources = None
        try:
            self._check_header()
            _, archive_errors = self._android_source_archive()
            self.errors.extend(archive_errors)
            self._check_owner_decisions()
            self._check_operations()
            self._check_call_sites()
            self._check_models()
            self._check_application()
            self._check_privacy_literals()
            exceptions_by_id = self._check_exceptions_registry()
            self._check_exception_usage(exceptions_by_id)
        except (TypeError, AttributeError, KeyError, ValueError, IndexError) as error:
            self.errors.append(
                f"malformed document: {type(error).__name__}: {error}"
            )
        return self.errors

    def report(self) -> dict:
        totals = Counter()
        gaps: list[dict] = []
        exceptions_used = Counter()
        capability_exceptions_used = Counter()
        capability_exceptions = 0
        by_operation = defaultdict(Counter)
        capability_gaps = 0
        open_capability_gaps = 0
        resolved_capability_gaps = 0
        models = self.data.get("models", [])
        for model in models:
            for row in model.get("rows", []):
                status = row.get("status")
                totals[status] += 1
                by_operation[row.get("operation")][status] += 1
                if status in ("gap", "unknown"):
                    gap = row.get("gap") or {}
                    gaps.append(
                        {
                            "scope": "model",
                            "model": model.get("code"),
                            "operation": row.get("operation"),
                            "callSite": row.get("callSite"),
                            "status": status,
                            "ticket": gap.get("ticket"),
                        }
                    )
                if status == "exception":
                    exceptions_used[row.get("exception")] += 1
                row_capability_exceptions = row.get("capabilityExceptions")
                if isinstance(row_capability_exceptions, dict):
                    for exception_id in row_capability_exceptions.values():
                        capability_exceptions += 1
                        capability_exceptions_used[exception_id] += 1
            for entry in model.get("capabilityGaps", []):
                capability_gaps += 1
                if entry.get("status") == "resolved":
                    resolved_capability_gaps += 1
                else:
                    open_capability_gaps += 1
        for row in self.data.get("application", []):
            status = row.get("status")
            totals[status] += 1
            by_operation[row.get("operation")][status] += 1
            if status in ("gap", "unknown"):
                gap = row.get("gap") or {}
                gaps.append(
                    {
                        "scope": "application",
                        "model": None,
                        "operation": row.get("operation"),
                        "callSite": row.get("callSite"),
                        "status": status,
                        "ticket": gap.get("ticket"),
                    }
                )
            if status == "exception":
                exceptions_used[row.get("exception")] += 1
        model_rows = sum(len(model.get("rows", [])) for model in models)
        application_rows = len(self.data.get("application", []))
        return {
            "schemaVersion": self.data.get("schemaVersion"),
            "sourceRevision": self.data.get("sourceRevision"),
            "matrix": DATA_RELATIVE,
            "registry": REGISTRY_RELATIVE,
            "models": len(models),
            "capabilities": sum(
                len(ids)
                for model in self.matrix.get("models", [])
                for ids in model.get("demoSettings", {}).values()
            ),
            "coveredCapabilities": sum(
                len(
                    {
                        capability
                        for row in model.get("rows", [])
                        for capability in row.get("capabilities", [])
                    }
                )
                for model in models
            ),
            "modelRows": model_rows,
            "applicationRows": application_rows,
            "rows": model_rows + application_rows,
            "operations": len(self.data.get("operations", [])),
            "callSites": len(self.data.get("callSites", [])),
            "capabilityGaps": capability_gaps,
            "openCapabilityGaps": open_capability_gaps,
            "resolvedCapabilityGaps": resolved_capability_gaps,
            "byStatus": {status: totals[status] for status in STATUSES},
            "byOperation": {
                operation: {status: counts[status] for status in STATUSES}
                for operation, counts in sorted(by_operation.items())
            },
            "exceptionsUsed": dict(sorted(exceptions_used.items())),
            "capabilityExceptions": capability_exceptions,
            "capabilityExceptionsUsed": dict(sorted(capability_exceptions_used.items())),
            "blockingA0": sum(totals[status] for status in FAILING_A0),
            "blockingA6": sum(totals[status] for status in FAILING_A6) + open_capability_gaps,
            "gaps": gaps,
        }

    # -- structural checks ---------------------------------------------

    def _check_header(self) -> None:
        data = self.data
        if data.get("schemaVersion") != SCHEMA_VERSION:
            self.errors.append(
                f"schemaVersion must be {SCHEMA_VERSION}, found {data.get('schemaVersion')!r}"
            )
        revision = data.get("sourceRevision")
        if not isinstance(revision, str) or not COMMIT_SHA.match(revision):
            self.errors.append(
                "sourceRevision must be a 40-character lowercase hexadecimal commit SHA"
            )
        for field, expected in (
            ("registry", REGISTRY_RELATIVE),
            ("sharedSurfaces", SHARED_SURFACES_RELATIVE),
            ("exceptions", EXCEPTIONS_RELATIVE),
            ("documentation", DOC_RELATIVE),
        ):
            if data.get(field) != expected:
                self.errors.append(f"{field} must be {expected!r}, found {data.get(field)!r}")
        if not (self.root / DOC_RELATIVE).is_file():
            self.errors.append(f"documentation target {DOC_RELATIVE} does not exist")
        policy = data.get("gatePolicy")
        if not isinstance(policy, dict):
            self.errors.append("gatePolicy must be an object")
        else:
            for mode, expected in GATE_POLICY.items():
                actual = policy.get(mode)
                if actual != expected:
                    self.errors.append(
                        f"gatePolicy.{mode} must be {json.dumps(expected, ensure_ascii=False)}"
                    )
        tickets = data.get("tickets")
        if not isinstance(tickets, dict) or not tickets:
            self.errors.append("tickets must be a non-empty object mapping #NNN to a title")
        else:
            for key, value in tickets.items():
                if not isinstance(key, str) or not TICKET.match(key):
                    self.errors.append(f"ticket key must match #NNN: {key!r}")
                if not isinstance(value, str) or not value.strip():
                    self.errors.append(f"ticket {key!r} needs a non-empty title")

    def _check_owner_decisions(self) -> dict:
        decisions = self.data.get("ownerDecisions")
        if not isinstance(decisions, dict):
            self.errors.append("ownerDecisions must be an object")
            return {}
        for decision_id, decision in decisions.items():
            if not isinstance(decision_id, str) or not OWNER_DECISION_ID.match(decision_id):
                self.errors.append(f"owner decision id must match OD-NNN: {decision_id!r}")
                continue
            if not isinstance(decision, dict):
                self.errors.append(f"{decision_id}: owner decision must be an object")
                continue
            unexpected = sorted(
                set(decision) - {"owner", "decidedAt", "reference", "summary"}
            )
            if unexpected:
                self.errors.append(f"{decision_id}: unexpected field(s) {unexpected}")
            owner = decision.get("owner")
            if not isinstance(owner, str) or not owner.strip():
                self.errors.append(f"{decision_id}: owner is required")
            decided_at = decision.get("decidedAt")
            if not isinstance(decided_at, str) or not DECIDED_AT.match(decided_at):
                self.errors.append(f"{decision_id}: decidedAt must be YYYY-MM-DD")
            reference = decision.get("reference")
            if not isinstance(reference, str) or not OWNER_DECISION_REF.match(reference):
                self.errors.append(
                    f"{decision_id}: reference must be a GitHub issue/pull comment link "
                    "with an anchor"
                )
            summary = decision.get("summary")
            if not isinstance(summary, str) or not summary.strip():
                self.errors.append(f"{decision_id}: summary is required")
        return decisions

    def _check_privacy_literals(self) -> None:
        text = json.dumps(self.data, ensure_ascii=False)
        matches = MAC_LITERAL.findall(text)
        if matches:
            self.errors.append(
                f"MAC-like literal found in the inventory ({len(matches)} occurrence(s)); "
                "describe peer records or indices instead"
            )

    def _check_operations(self) -> None:
        operations = self.data.get("operations")
        if not isinstance(operations, list):
            self.errors.append("operations must be a list")
            return
        seen = set()
        for operation in operations:
            if not isinstance(operation, dict):
                self.errors.append("every operation must be an object")
                continue
            operation_id = operation.get("id")
            if not isinstance(operation_id, str) or not operation_id:
                self.errors.append("every operation needs a string id")
                continue
            if operation_id in seen:
                self.errors.append(f"duplicate operation {operation_id}")
            seen.add(operation_id)
            expected_kind = MODEL_OPERATIONS.get(operation_id) or APPLICATION_OPERATIONS.get(
                operation_id
            )
            if expected_kind is None:
                self.errors.append(f"operation {operation_id!r} is not declared by the gate vocabulary")
            elif operation.get("kind") != expected_kind:
                self.errors.append(
                    f"operation {operation_id}: kind must be {expected_kind!r}, found "
                    f"{operation.get('kind')!r}"
                )
            if not isinstance(operation.get("description"), str) or not operation["description"].strip():
                self.errors.append(f"operation {operation_id}: description is required")
        missing = sorted((set(MODEL_OPERATIONS) | set(APPLICATION_OPERATIONS)) - seen)
        if missing:
            self.errors.append(f"operations missing from the inventory: {', '.join(missing)}")
        extra = sorted(seen - (set(MODEL_OPERATIONS) | set(APPLICATION_OPERATIONS)))
        if extra:
            self.errors.append(f"operations not declared by the gate vocabulary: {', '.join(extra)}")

    def _check_call_sites(self) -> None:
        call_sites = self.data.get("callSites")
        if not isinstance(call_sites, list):
            self.errors.append("callSites must be a list")
            return
        seen = set()
        for call_site in call_sites:
            if not isinstance(call_site, dict):
                self.errors.append("every call site must be an object")
                continue
            call_site_id = call_site.get("id")
            if not isinstance(call_site_id, str) or not call_site_id:
                self.errors.append("every call site needs a string id")
                continue
            if call_site_id in seen:
                self.errors.append(f"duplicate call site {call_site_id}")
            seen.add(call_site_id)
            if call_site.get("kind") not in ("ui", "system", "storage", "connection"):
                self.errors.append(
                    f"call site {call_site_id}: kind must be ui, system, storage or connection"
                )
            reference = call_site.get("ref")
            if not isinstance(reference, str) or not reference.startswith("source:"):
                self.errors.append(f"call site {call_site_id}: ref must be a source: reference")
                continue
            error = self._resolve_baseline_reference(reference)
            if error:
                self.errors.append(f"call site {call_site_id}: {error}")
            if not isinstance(call_site.get("description"), str) or not call_site["description"].strip():
                self.errors.append(f"call site {call_site_id}: description is required")
        if not seen:
            self.errors.append("callSites must not be empty")

    def _registry_models(self) -> dict[str, dict]:
        models = self.matrix.get("models")
        if not isinstance(models, list) or not models:
            raise GateError(f"{REGISTRY_RELATIVE}: models must be a non-empty list")
        by_code = {}
        for model in models:
            code = model.get("code")
            if not isinstance(code, str) or code in by_code:
                raise GateError(f"{REGISTRY_RELATIVE}: duplicate or missing model code {code!r}")
            by_code[code] = model
        return by_code

    def _operation_ids(self) -> set[str]:
        return {operation.get("id") for operation in self.data.get("operations", []) if isinstance(operation, dict)}

    def _call_site_ids(self) -> set[str]:
        return {call_site.get("id") for call_site in self.data.get("callSites", []) if isinstance(call_site, dict)}

    def _check_models(self) -> None:
        registry_models = self._registry_models()
        models = self.data.get("models")
        if not isinstance(models, list):
            self.errors.append("models must be a list")
            return
        codes: list[str] = []
        operation_ids = self._operation_ids()
        call_site_ids = self._call_site_ids()
        for model in models:
            if not isinstance(model, dict):
                self.errors.append("every model must be an object")
                continue
            code = model.get("code")
            if not isinstance(code, str):
                self.errors.append("every model needs a string code")
                continue
            codes.append(code)
            registry_model = registry_models.get(code)
            if registry_model is None:
                self.errors.append(f"model {code} is not in {REGISTRY_RELATIVE}")
                continue
            for field in ("family", "legacyDriver"):
                if model.get(field) != registry_model.get(field):
                    self.errors.append(f"{code}: {field} diverges from {REGISTRY_RELATIVE}")
            notes = model.get("notes")
            if notes is not None and (
                not isinstance(notes, list)
                or not all(isinstance(note, str) and note.strip() for note in notes)
            ):
                self.errors.append(f"{code}: notes must be a list of non-empty strings")
            self._check_model_rows(code, model, registry_model, operation_ids, call_site_ids)
        duplicate_codes = sorted(code for code, count in Counter(codes).items() if count > 1)
        if duplicate_codes:
            self.errors.append(f"duplicate model codes: {', '.join(duplicate_codes)}")
        if len(models) != len(registry_models):
            self.errors.append(
                f"the Android matrix has {len(models)} models, {REGISTRY_RELATIVE} has "
                f"{len(registry_models)}"
            )
        missing = sorted(set(registry_models) - set(codes))
        if missing:
            self.errors.append(f"models missing from the Android matrix: {', '.join(missing)}")
        extra = sorted(set(codes) - set(registry_models))
        if extra:
            self.errors.append(f"models not in {REGISTRY_RELATIVE}: {', '.join(extra)}")

    def _check_model_rows(
        self,
        code: str,
        model: dict,
        registry_model: dict,
        operation_ids: set[str],
        call_site_ids: set[str],
    ) -> None:
        expected = model_capabilities(registry_model)
        rows = model.get("rows")
        if not isinstance(rows, list) or not rows:
            self.errors.append(f"{code}: rows must be a non-empty list")
            rows = []
        keys: list[tuple] = []
        for row in rows:
            if not isinstance(row, dict):
                self.errors.append(f"{code}: every row must be an object")
                continue
            label = f"{code}/{row.get('operation')}/{row.get('callSite')}"
            unexpected = sorted(set(row) - ROW_FIELDS)
            if unexpected:
                self.errors.append(f"{label}: unexpected row field(s) {unexpected}")
            operation = row.get("operation")
            call_site = row.get("callSite")
            if operation not in operation_ids:
                self.errors.append(f"{label}: unknown operation {operation!r}")
            elif operation not in MODEL_OPERATIONS:
                self.errors.append(f"{label}: {operation!r} is not a model operation")
            if call_site not in call_site_ids:
                self.errors.append(f"{label}: unknown call site {call_site!r}")
            keys.append((operation, call_site))
            capabilities = row.get("capabilities")
            if not isinstance(capabilities, list) or not capabilities:
                self.errors.append(f"{label}: capabilities must be a non-empty list")
                capabilities = []
            duplicates = sorted(
                capability
                for capability, count in Counter(capabilities).items()
                if count > 1
            )
            if duplicates:
                self.errors.append(f"{label}: duplicate capabilities: {', '.join(duplicates)}")
            for capability in capabilities:
                if not isinstance(capability, str) or capability not in expected:
                    self.errors.append(
                        f"{label}: capability {capability!r} is not in {code}'s demoSettings"
                    )
            self._check_row_common(label, row, legacy_matrix_code=code)
        duplicate_keys = [
            key for key, count in Counter(keys).items() if count > 1
        ]
        if duplicate_keys:
            for operation, call_site in duplicate_keys:
                self.errors.append(
                    f"{code}/{operation}/{call_site}: duplicate key (model, operation, call site)"
                )
        present_operations = [
            row.get("operation") for row in rows if isinstance(row, dict)
        ]
        missing_operations = [
            operation for operation in MODEL_OPERATIONS if operation not in present_operations
        ]
        if missing_operations:
            self.errors.append(
                f"{code}: missing required model operation(s): "
                + ", ".join(missing_operations)
            )
        for operation, expected_call_site in MODEL_OPERATION_CALLSITES.items():
            for row in rows:
                if not isinstance(row, dict) or row.get("operation") != operation:
                    continue
                if row.get("callSite") != expected_call_site:
                    self.errors.append(
                        f"{code}/{operation}: call site must be {expected_call_site!r}, "
                        f"found {row.get('callSite')!r}"
                    )
        expected_by_operation = {
            "read-settings": set(expected),
            "read-settings-notification": set(expected),
            "read-settings-widget": set(expected),
            "write-settings": {
                capability
                for capability, group in expected.items()
                if group in ("controls", "actions")
            },
        }
        for row in rows:
            if not isinstance(row, dict):
                continue
            operation = row.get("operation")
            wanted = expected_by_operation.get(operation)
            if wanted is None:
                continue
            capabilities = row.get("capabilities")
            actual = (
                {capability for capability in capabilities if isinstance(capability, str)}
                if isinstance(capabilities, list)
                else set()
            )
            missing = sorted(wanted - actual)
            extra = sorted(actual - wanted)
            if missing:
                self.errors.append(
                    f"{code}/{operation}: missing capabilities required for this operation: "
                    + ", ".join(missing)
                )
            if extra:
                self.errors.append(
                    f"{code}/{operation}: capabilities outside this operation's membership: "
                    + ", ".join(extra)
                )
        self._check_capability_gaps(code, model, expected)

    def _check_capability_gaps(self, code: str, model: dict, expected: dict[str, str]) -> None:
        gaps = model.get("capabilityGaps", [])
        if not isinstance(gaps, list):
            self.errors.append(f"{code}: capabilityGaps must be a list")
            return
        actual: dict[str, set[str]] = {}
        for entry in gaps:
            if not isinstance(entry, dict):
                self.errors.append(f"{code}: every capabilityGaps entry must be an object")
                continue
            capability = entry.get("capability")
            label = f"{code}/capabilityGaps/{capability}"
            unexpected = sorted(
                set(entry)
                - {"capability", "ticket", "reason", "sharedExceptions", "status", "evidence"}
            )
            if unexpected:
                self.errors.append(f"{label}: unexpected field(s) {unexpected}")
            if not isinstance(capability, str) or capability not in expected:
                self.errors.append(f"{label}: capability is not in {code}'s demoSettings")
                continue
            if capability in actual:
                self.errors.append(f"{label}: duplicate capability gap")
            shared = entry.get("sharedExceptions", [])
            if not isinstance(shared, list) or not all(isinstance(item, str) for item in shared):
                self.errors.append(f"{label}: sharedExceptions must be a list of exception ids")
                shared = []
            actual[capability] = set(shared)
            ticket = entry.get("ticket")
            if not isinstance(ticket, str) or not TICKET.match(ticket):
                self.errors.append(f"{label}: ticket is required in #NNN form")
            elif ticket not in self.data.get("tickets", {}):
                self.errors.append(f"{label}: ticket {ticket} is not declared in tickets")
            if not isinstance(entry.get("reason"), str) or not entry["reason"].strip():
                self.errors.append(f"{label}: reason is required")
            status = entry.get("status")
            if status not in ("gap", "resolved"):
                self.errors.append(f"{label}: status must be 'gap' or 'resolved'")
            evidence = entry.get("evidence", [])
            if not isinstance(evidence, list) or not all(
                isinstance(item, str) for item in evidence
            ):
                self.errors.append(f"{label}: evidence must be a list of strings")
                evidence = []
            for reference in evidence:
                error = self._resolve_reference(reference)
                if error:
                    self.errors.append(f"{label}: {error}")
            if status == "resolved":
                if not evidence:
                    self.errors.append(f"{label}: resolved capabilityGap needs evidence")
                elif not any(
                    reference.startswith(("test:", "run:")) for reference in evidence
                ):
                    self.errors.append(
                        f"{label}: resolved capabilityGap needs test: or run: evidence, "
                        "not source/doc only"
                    )
            elif status == "gap" and evidence:
                self.errors.append(f"{label}: gap capabilityGap must not claim evidence")
        expected_gaps = self._expected_shared_gaps().get(code, {})
        missing = sorted(set(expected_gaps) - set(actual))
        extra = sorted(set(actual) - set(expected_gaps))
        if missing:
            self.errors.append(
                f"{code}: shared-surface capability gap(s) missing from capabilityGaps: "
                + ", ".join(missing)
            )
        if extra:
            self.errors.append(
                f"{code}: capabilityGaps not backed by {SHARED_SURFACES_RELATIVE}: "
                + ", ".join(extra)
            )
        for capability in sorted(set(actual) & set(expected_gaps)):
            if actual[capability] != expected_gaps[capability]:
                self.errors.append(
                    f"{code}/capabilityGaps/{capability}: sharedExceptions diverge from "
                    f"{SHARED_SURFACES_RELATIVE}"
                )

    def _expected_shared_gaps(self) -> dict[str, dict[str, set[str]]]:
        """Capabilities not verified on both shared modular surfaces."""
        codes = set(self._registry_models())
        result: dict[str, dict[str, set[str]]] = defaultdict(dict)
        for model in self.shared.get("models", []):
            code = model.get("code")
            if code not in codes:
                continue
            for capability in model.get("capabilities", []):
                capability_id = capability.get("id")
                statuses = []
                exceptions = set()
                for surface in ("desktop-pilot", "cli"):
                    status, exception = _cell_status(capability.get(surface, "unknown"))
                    statuses.append(status)
                    if exception:
                        exceptions.add(exception)
                if any(status != "verified" for status in statuses):
                    result[code][capability_id] = exceptions
        return dict(result)

    def _check_application(self) -> None:
        rows = self.data.get("application")
        if not isinstance(rows, list) or not rows:
            self.errors.append("application must be a non-empty list")
            return
        operation_ids = self._operation_ids()
        call_site_ids = self._call_site_ids()
        keys: list[tuple] = []
        for row in rows:
            if not isinstance(row, dict):
                self.errors.append("every application row must be an object")
                continue
            label = f"application/{row.get('operation')}/{row.get('callSite')}"
            unexpected = sorted(set(row) - APPLICATION_ROW_FIELDS)
            if unexpected:
                self.errors.append(f"{label}: unexpected row field(s) {unexpected}")
            operation = row.get("operation")
            call_site = row.get("callSite")
            if operation not in operation_ids:
                self.errors.append(f"{label}: unknown operation {operation!r}")
            elif operation not in APPLICATION_OPERATIONS:
                self.errors.append(f"{label}: {operation!r} is not an application operation")
            if call_site not in call_site_ids:
                self.errors.append(f"{label}: unknown call site {call_site!r}")
            keys.append((operation, call_site))
            self._check_row_common(label, row, legacy_matrix_code=None)
        for key, count in Counter(keys).items():
            if count > 1:
                self.errors.append(
                    f"application/{key[0]}/{key[1]}: duplicate key (operation, call site)"
                )
        expected = set(APPLICATION_ROWS)
        missing = sorted(expected - set(keys))
        if missing:
            self.errors.append(
                "application inventory is missing: "
                + ", ".join(f"{operation} @ {call_site}" for operation, call_site in missing)
            )
        extra = sorted(set(keys) - expected)
        if extra:
            self.errors.append(
                "unexpected application rows: "
                + ", ".join(f"{operation} @ {call_site}" for operation, call_site in extra)
            )

    def _check_row_common(self, label: str, row: dict, legacy_matrix_code: str | None) -> None:
        legacy = row.get("legacy")
        if not isinstance(legacy, list) or not legacy or not all(isinstance(item, str) for item in legacy):
            self.errors.append(f"{label}: legacy must be a non-empty list of references")
            legacy = []
        for reference in legacy:
            error = self._resolve_baseline_reference(reference)
            if error:
                self.errors.append(f"{label}: legacy {error}")
        if legacy_matrix_code is not None:
            if not any(reference.startswith("matrix:") for reference in legacy):
                self.errors.append(
                    f"{label}: legacy needs a matrix: reference for {legacy_matrix_code}"
                )
            if not any(reference.startswith("source:") for reference in legacy):
                self.errors.append(f"{label}: legacy needs a source: reference")
        legacy_sha = row.get("legacySha")
        if legacy_sha != self.data.get("sourceRevision"):
            self.errors.append(f"{label}: legacySha must equal sourceRevision")
        for field in ("availability", "values", "newPath"):
            value = row.get(field)
            if not isinstance(value, str) or not value.strip():
                self.errors.append(f"{label}: {field} is required")
        status = row.get("status")
        if status not in STATUSES:
            self.errors.append(f"{label}: status {status!r} is not in {list(STATUSES)}")
            return
        capability_exceptions = row.get("capabilityExceptions")
        if capability_exceptions is not None:
            if status not in ("verified", "gap"):
                self.errors.append(
                    f"{label}: capabilityExceptions is only valid on verified or gap rows"
                )
            if "exception" in row:
                self.errors.append(
                    f"{label}: capabilityExceptions cannot be combined with a row exception"
                )
            if not isinstance(capability_exceptions, dict) or not capability_exceptions:
                self.errors.append(
                    f"{label}: capabilityExceptions must be a non-empty object"
                )
            else:
                capabilities_value = row.get("capabilities")
                capabilities_value = (
                    capabilities_value if isinstance(capabilities_value, list) else []
                )
                for capability, exception_id in capability_exceptions.items():
                    if capability not in capabilities_value:
                        self.errors.append(
                            f"{label}: capabilityExceptions names {capability!r} "
                            "outside the row capabilities"
                        )
                    if not isinstance(exception_id, str) or not EXCEPTION_ID.match(exception_id):
                        self.errors.append(
                            f"{label}: capabilityExceptions[{capability!r}] needs an AEXC-NNN id"
                        )
        evidence = row.get("evidence", [])
        if not isinstance(evidence, list) or not all(isinstance(item, str) for item in evidence):
            self.errors.append(f"{label}: evidence must be a list of strings")
            evidence = []
        if status == "verified":
            if not evidence:
                self.errors.append(f"{label}: verified needs evidence")
            for reference in evidence:
                error = self._resolve_reference(reference)
                if error:
                    self.errors.append(f"{label}: {error}")
            if not any(reference.startswith(("test:", "run:")) for reference in evidence):
                self.errors.append(
                    f"{label}: verified needs test: or run: evidence, not source/doc only"
                )
            if "gap" in row or "exception" in row:
                self.errors.append(f"{label}: verified must not carry gap or exception")
        elif status == "gap":
            gap = row.get("gap")
            if not isinstance(gap, dict):
                self.errors.append(f"{label}: gap status needs a gap object")
            else:
                ticket = gap.get("ticket")
                if not isinstance(ticket, str) or not TICKET.match(ticket):
                    self.errors.append(f"{label}: gap needs a ticket in #NNN form")
                elif ticket not in self.data.get("tickets", {}):
                    self.errors.append(f"{label}: gap ticket {ticket} is not declared in tickets")
                if not isinstance(gap.get("reason"), str) or not gap["reason"].strip():
                    self.errors.append(f"{label}: gap needs a reason")
            for reference in evidence:
                error = self._resolve_reference(reference)
                if error:
                    self.errors.append(f"{label}: {error}")
            if "exception" in row:
                self.errors.append(f"{label}: gap must not carry exception")
        elif status == "exception":
            exception_id = row.get("exception")
            if not isinstance(exception_id, str) or not EXCEPTION_ID.match(exception_id):
                self.errors.append(f"{label}: exception needs an AEXC-NNN id")
            if not evidence:
                self.errors.append(f"{label}: exception needs evidence")
            for reference in evidence:
                error = self._resolve_reference(reference)
                if error:
                    self.errors.append(f"{label}: {error}")
            if "gap" in row:
                self.errors.append(f"{label}: exception must not carry gap")
        elif status == "unknown":
            if evidence:
                self.errors.append(f"{label}: unknown must not claim evidence")
            if "gap" in row or "exception" in row:
                self.errors.append(f"{label}: unknown must not carry gap or exception")

    # -- evidence ------------------------------------------------------

    def _android_source_archive(self) -> tuple[set[tuple[str, str]], list[str]]:
        if self._legacy_android_sources is None:
            contract = _contract_module()
            try:
                ledger = load_json(self.root / contract.PROVENANCE_RELATIVE)
            except GateError as error:
                self._legacy_android_sources = set(), [str(error)]
            else:
                self._legacy_android_sources = contract.validate_historical_android_sources(
                    ledger.get("androidSources"), self.root, self.data.get("sourceRevision")
                )
        return self._legacy_android_sources

    def _resolve_baseline_reference(self, reference: str) -> str | None:
        """Only legacy rows and their historical call sites may use the source archive."""
        contract = _contract_module()
        citation = contract.historical_android_source_reference(reference)
        if citation is None:
            if reference.startswith("source:"):
                path, _, _ = reference.removeprefix("source:").partition("::")
                if not contract._safe_repository_path(path):
                    return f"historical evidence {path!r} must use a repository-relative path"
            return self._resolve_reference(reference)
        attestations, _ = self._android_source_archive()
        if citation in attestations:
            path, _ = citation
            if path in contract.ANDROID_HISTORICAL_RUST_PATHS and (self.root / path).exists():
                return self._resolve_reference(reference)
            return None
        return (
            f"historical Android source {citation[0]}::{citation[1]}@"
            f"{self.data.get('sourceRevision')} is not covered by {contract.PROVENANCE_RELATIVE}"
        )

    def _resolve_reference(
        self,
        reference: str,
        model_code: str | None = None,
        capability_id: str | None = None,
    ) -> str | None:
        kind, separator, rest = reference.partition(":")
        if not separator or kind not in EVIDENCE_KINDS or not rest:
            return f"evidence {reference!r} needs one of {list(EVIDENCE_KINDS)} and a target"
        if kind == "matrix":
            return self._resolve_matrix(rest, model_code, capability_id)
        path_text, _, anchor = rest.partition("::")
        if kind == "run":
            return self._resolve_run(path_text, anchor)
        if kind == "test":
            return self._resolve_test(path_text, anchor)
        path = self.root / path_text
        if not path.is_file():
            if path_text.startswith("lib/src/devices/"):
                error = _contract_module().resolve_historical_source(
                    self.root,
                    path_text,
                    anchor or None,
                    self.data.get("sourceRevision"),
                )
                if error is None:
                    return None
                return f"evidence target {path_text} does not exist: {error}"
            return f"evidence target {path_text} does not exist"
        if not anchor:
            return None
        try:
            text = path.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError) as error:
            return f"evidence target {path_text} is unreadable: {error}"
        if anchor not in text:
            return f"evidence target {path_text} does not contain {anchor!r}"
        return None

    def _resolve_test(self, path_text: str, anchor: str) -> str | None:
        """Requires a real test definition in a test source, never a substring.

        `source:`/`doc:`/`fixture:` keep their anchor rules and `run:` uses its
        committed-log rule; a `test:` reference names an executable test by its
        exact definition in the matching language's test source set.
        """
        if not path_text:
            return "test evidence needs a test source path"
        if not anchor or not anchor.strip():
            return f"test evidence {path_text!r} needs an exact test name after ::"
        if anchor != anchor.strip() or any(char in anchor for char in "\r\n"):
            return f"test evidence {path_text!r} has an invalid test name {anchor!r}"
        suffix = Path(path_text).suffix
        language = TEST_LANGUAGES.get(suffix)
        if language is None:
            return (
                f"test evidence {path_text!r} must point at a .rs, .kt or .py "
                "test source file"
            )
        path = self.root / path_text
        if not path.is_file():
            return f"evidence target {path_text} does not exist"
        try:
            text = path.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError) as error:
            return f"evidence target {path_text} is unreadable: {error}"
        if not _is_test_source_path(path_text, language, text):
            return f"test evidence {path_text!r} is not in a {language} test source set"
        name = (
            anchor[1:-1]
            if len(anchor) >= 2 and anchor.startswith("`") and anchor.endswith("`")
            else anchor
        )
        cache = getattr(self, "_test_names_cache", None)
        if cache is None:
            cache = {}
            self._test_names_cache = cache
        cache_key = (language, str(path))
        if language == "rust":
            names = cache.get(cache_key)
            if names is None:
                names = _rust_test_names(text)
                cache[cache_key] = names
            if name not in names:
                return (
                    f"test evidence {path_text}::{anchor} is not a declared #[test] "
                    "function (a comment, plain function, partial name or renamed "
                    "test does not satisfy a test: reference)"
                )
            return None
        if language == "kotlin":
            names = cache.get(cache_key)
            if names is None:
                names = _kotlin_test_names(text)
                cache[cache_key] = names
            if name not in names:
                return (
                    f"test evidence {path_text}::{anchor} is not a declared @Test "
                    "Kotlin function"
                )
            return None
        parsed = cache.get(cache_key)
        if parsed is None:
            parsed = _python_test_names(text)
            cache[cache_key] = parsed
        definitions, methods = parsed
        if "." in name:
            class_name, _, method_name = name.rpartition(".")
            if class_name not in methods or method_name not in methods[class_name]:
                return (
                    f"test evidence {path_text}::{anchor} is not a defined Python "
                    "class test method"
                )
            if not method_name.startswith("test"):
                return (
                    f"test evidence {path_text}::{anchor} is not an executable Python "
                    "test (the method name must start with test)"
                )
            return None
        if name not in definitions:
            return (
                f"test evidence {path_text}::{anchor} is not a defined top-level "
                "Python test function"
            )
        if not name.startswith("test"):
            return (
                f"test evidence {path_text}::{anchor} is not an executable Python "
                "test (the function name must start with test)"
            )
        return None

    def _resolve_run(self, path_text: str, anchor: str) -> str | None:
        if not RUN_EVIDENCE_PATH.match(path_text):
            return (
                f"run evidence {path_text!r} must point at a committed run log under "
                "docs/evidence/ (*-checks.txt, *-uia.txt, *-gate-windows.txt or *.log)"
            )
        if not anchor or not RUN_EVIDENCE_ANCHOR.match(anchor):
            return (
                f"run evidence {path_text!r} needs a PASS/FAIL log line after ::, "
                "not a whole file or a summary"
            )
        path = self.root / path_text
        if not path.is_file():
            return f"evidence target {path_text} does not exist"
        try:
            text = path.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError) as error:
            return f"evidence target {path_text} is unreadable: {error}"
        if anchor not in text:
            return f"evidence target {path_text} does not contain {anchor!r}"
        return None

    def _resolve_matrix(
        self, rest: str, model_code: str | None, capability_id: str | None
    ) -> str | None:
        path_text, separator, anchor = rest.partition("#")
        if not separator:
            return f"matrix evidence {rest!r} needs a #model anchor"
        if path_text != REGISTRY_RELATIVE:
            return f"matrix evidence must point at {REGISTRY_RELATIVE}"
        parts = [part for part in anchor.split("/") if part]
        if not parts:
            return f"matrix evidence {rest!r} needs a model code"
        anchor_code = parts[0]
        if model_code is not None and anchor_code != model_code:
            return f"matrix evidence names {anchor_code} on the {model_code} row"
        registry_models = self._registry_models()
        registry_model = registry_models.get(anchor_code)
        if registry_model is None:
            return f"matrix evidence names unknown model {anchor_code}"
        field = parts[1:]
        if not field:
            return None
        if field[0] != "demoSettings":
            return f"matrix evidence {rest!r} only resolves demoSettings rows"
        demos = registry_model.get("demoSettings", {})
        if len(field) == 1:
            if not any(demos.values()):
                return f"matrix evidence: {anchor_code} has no demoSettings rows"
            return None
        if len(field) != 2 or field[1] not in demos:
            return f"matrix evidence {rest!r} needs demoSettings/<group>"
        if capability_id is not None and capability_id not in demos[field[1]]:
            return f"matrix evidence: {anchor_code} {field[1]} does not list {capability_id}"
        if not demos[field[1]]:
            return f"matrix evidence: {anchor_code} {field[1]} is empty"
        return None

    # -- exceptions ----------------------------------------------------

    def _check_exceptions_registry(self) -> dict[str, dict]:
        declared: dict[str, dict] = {}
        registry_codes = set(self._registry_models())
        operation_ids = self._operation_ids()
        call_site_ids = self._call_site_ids()
        for row in self.exceptions:
            exception_id = row.get("id", "")
            label = exception_id or "<missing exception id>"
            if not EXCEPTION_ID.match(exception_id):
                self.errors.append(f"exception {exception_id!r} must match AEXC-NNN")
                continue
            if exception_id in declared:
                self.errors.append(f"duplicate exception {exception_id}")
                continue
            try:
                models = _split_scope(row["models"], f"{label}.models")
                capabilities = _split_scope(row["capabilities"], f"{label}.capabilities")
                operations = _split_scope(row["operations"], f"{label}.operations")
                call_sites = _split_scope(row["call_sites"], f"{label}.call sites")
            except GateError as error:
                self.errors.append(str(error))
                continue
            if models is not None:
                unknown = sorted(set(models) - registry_codes)
                if unknown:
                    self.errors.append(f"{exception_id}: unknown models {', '.join(unknown)}")
            if operations is not None:
                unknown = sorted(set(operations) - operation_ids)
                if unknown:
                    self.errors.append(f"{exception_id}: unknown operations {', '.join(unknown)}")
            if call_sites is not None:
                unknown = sorted(set(call_sites) - call_site_ids)
                if unknown:
                    self.errors.append(
                        f"{exception_id}: unknown call sites {', '.join(unknown)}"
                    )
            decision = row.get("decision", "").strip()
            if not OWNER_DECISION_ID.match(decision):
                self.errors.append(
                    f"{exception_id}: decision must name an owner decision OD-NNN"
                )
            elif decision not in (self.data.get("ownerDecisions") or {}):
                self.errors.append(
                    f"{exception_id}: owner decision {decision} is not declared in ownerDecisions"
                )
            if not row.get("reason", "").strip():
                self.errors.append(f"{exception_id}: a reason is required")
            evidence = [item.strip() for item in row.get("evidence", "").split(";") if item.strip()]
            if not evidence:
                self.errors.append(f"{exception_id}: evidence is required")
            for reference in evidence:
                error = self._resolve_reference(reference)
                if error:
                    self.errors.append(f"{exception_id}: {error}")
            declared[exception_id] = {
                "models": models,
                "capabilities": capabilities,
                "operations": operations,
                "call_sites": call_sites,
                "decision": decision,
                "reason": row.get("reason", ""),
            }
        return declared

    def _check_exception_usage(self, declared: dict[str, dict]) -> None:
        used = defaultdict(list)
        rows = []
        for model in self.data.get("models", []):
            for row in model.get("rows", []):
                rows.append((model.get("code"), row))
        for row in self.data.get("application", []):
            rows.append((None, row))

        def check_grant(code, row, exception_id, capabilities, label):
            if exception_id not in declared:
                self.errors.append(
                    f"{exception_id} is not declared in {EXCEPTIONS_RELATIVE}"
                )
                return
            rule = declared[exception_id]
            if code is not None:
                if rule["models"] is not None and code not in rule["models"]:
                    self.errors.append(f"{label}: exception {exception_id} does not cover this model")
                for capability in capabilities:
                    if rule["capabilities"] is not None and capability not in rule["capabilities"]:
                        self.errors.append(
                            f"{label}: exception {exception_id} does not cover capability "
                            f"{capability}"
                        )
            else:
                if rule["models"] is not None:
                    self.errors.append(
                        f"{label}: exception {exception_id} declares models but the row is application-wide"
                    )
            if rule["operations"] is not None and row.get("operation") not in rule["operations"]:
                self.errors.append(
                    f"{label}: exception {exception_id} does not cover operation "
                    f"{row.get('operation')}"
                )
            if rule["call_sites"] is not None and row.get("callSite") not in rule["call_sites"]:
                self.errors.append(
                    f"{label}: exception {exception_id} does not cover call site "
                    f"{row.get('callSite')}"
                )

        for code, row in rows:
            label = self._row_label(code, row)
            if row.get("status") == "exception":
                exception_id = row.get("exception")
                if isinstance(exception_id, str):
                    capabilities = row.get("capabilities", [])
                    used[exception_id].append((code, row, capabilities))
                    check_grant(code, row, exception_id, capabilities, label)
                continue
            if row.get("exception"):
                self.errors.append(
                    f"{label}: exception is only valid with status exception"
                )
            capability_exceptions = row.get("capabilityExceptions")
            if not isinstance(capability_exceptions, dict):
                continue
            for capability, exception_id in capability_exceptions.items():
                if not isinstance(exception_id, str):
                    continue
                used[exception_id].append((code, row, [capability]))
                check_grant(code, row, exception_id, [capability], f"{label} [{capability}]")

        for exception_id, rule in declared.items():
            rows_used = used[exception_id]
            if not rows_used:
                self.errors.append(
                    f"exception {exception_id} is declared but never used ({rule['reason']})"
                )
                continue
            used_models = {code for code, _row, _caps in rows_used if code is not None}
            used_capabilities = {
                capability for _code, _row, caps in rows_used for capability in caps
            }
            used_operations = {row.get("operation") for _code, row, _caps in rows_used}
            used_call_sites = {row.get("callSite") for _code, row, _caps in rows_used}
            for dimension, declared_values, used_values in (
                ("model", rule["models"], used_models),
                ("capability", rule["capabilities"], used_capabilities),
                ("operation", rule["operations"], used_operations),
                ("call site", rule["call_sites"], used_call_sites),
            ):
                if declared_values is None:
                    continue
                unused = [value for value in declared_values if value not in used_values]
                if unused:
                    self.errors.append(
                        f"exception {exception_id} declares {dimension}(s) no row uses: "
                        + ", ".join(unused)
                    )
        used_decisions = {
            declared[exception_id]["decision"]
            for exception_id, rows_used in used.items()
            if rows_used and exception_id in declared
        }
        decisions = self.data.get("ownerDecisions")
        if isinstance(decisions, dict):
            for decision_id in decisions:
                if decision_id not in used_decisions:
                    self.errors.append(
                        f"owner decision {decision_id} is not used by any exception"
                    )

    @staticmethod
    def _row_label(code: str | None, row: dict) -> str:
        who = f"{code}/" if code else "application/"
        return f"{who}{row.get('operation')}/{row.get('callSite')}"


# -- CLI -------------------------------------------------------------------


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description="Android model × operation × call-site parity inventory gate (#421)."
    )
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--report", action="store_true", help="print the inventory state, exit 0")
    mode.add_argument(
        "--check",
        action="store_true",
        help="A0 gate: structural errors and unknown rows block; tracked gaps are accepted",
    )
    parser.add_argument(
        "--strict",
        action="store_true",
        help="A6 gate: gaps block as well; use with --check",
    )
    parser.add_argument("--root", type=Path, default=ROOT, help="repository root")
    parser.add_argument("--json", action="store_true", help="machine-readable report")
    parser.add_argument(
        "--max-gaps",
        type=int,
        default=20,
        help="how many gap rows --report prints (default: 20, 0 for all)",
    )
    return parser


def print_report(report: dict, max_gaps: int) -> None:
    totals = report["byStatus"]
    print("Android parity inventory")
    print(f"  matrix:      {DATA_RELATIVE} ({report['models']} models, {report['rows']} rows)")
    print(f"  registry:    {REGISTRY_RELATIVE} ({report['capabilities']} capabilities)")
    print(f"  source:      {report['sourceRevision']}")
    print(
        f"  rows:        {report['modelRows']} model rows + {report['applicationRows']} "
        f"application rows = {report['rows']}"
    )
    print(
        f"  covered:     {report['coveredCapabilities']}/{report['capabilities']} registry "
        f"capabilities; {report['capabilityGaps']} shared-surface capability gaps "
        f"({report['openCapabilityGaps']} open, {report['resolvedCapabilityGaps']} resolved)"
    )
    for status in STATUSES:
        print(f"  {status:10s} {totals[status]:5d}")
    print(
        f"  blocking:    A0 {report['blockingA0']}, A6 strict {report['blockingA6']} "
        f"(rows + open capabilityGaps; verified + owner-approved exception only)"
    )
    if report["exceptionsUsed"] or report["capabilityExceptionsUsed"]:
        print("Exceptions used:")
        for exception_id, count in report["exceptionsUsed"].items():
            print(f"  {exception_id:8s} {count} rows")
        for exception_id, count in report["capabilityExceptionsUsed"].items():
            print(f"  {exception_id:8s} {count} capability rows")
    else:
        print("Exceptions used: none (Desktop/CLI exceptions are not inherited)")
    gaps = report["gaps"]
    if gaps:
        print(f"Tracked gaps: {len(gaps)}")
        selected = gaps if max_gaps == 0 else gaps[:max_gaps]
        for gap in selected:
            who = f"{gap['model']}/" if gap["model"] else ""
            print(
                f"  {gap['status']:7s} {who}{gap['operation']} @ {gap['callSite']}"
                f" -> {gap['ticket']}"
            )
        if len(selected) < len(gaps):
            print(f"  ... {len(gaps) - len(selected)} more")


def main(argv: list[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    try:
        gate = AndroidGate(args.root)
        errors = gate.validate()
    except GateError as error:
        print(f"android parity inventory: {error}", file=sys.stderr)
        return 2
    except (TypeError, AttributeError, KeyError, ValueError, IndexError) as error:
        print(f"android parity inventory: malformed document: {error}", file=sys.stderr)
        return 2
    if errors:
        print(f"android parity inventory: {len(errors)} structural error(s)", file=sys.stderr)
        for error in errors[:50]:
            print(f"  {error}", file=sys.stderr)
        if len(errors) > 50:
            print(f"  ... {len(errors) - 50} more", file=sys.stderr)
        return 2
    report = gate.report()
    if args.report:
        if args.json:
            print(json.dumps(report, ensure_ascii=False, indent=1))
        else:
            print_report(report, args.max_gaps)
        return 0
    blocking = report["blockingA6"] if args.strict else report["blockingA0"]
    mode = "A6 strict" if args.strict else "A0"
    if blocking:
        row_blocking = report["blockingA6"] - report["openCapabilityGaps"] if args.strict else blocking
        open_gaps = report["openCapabilityGaps"] if args.strict else 0
        print(
            f"android parity inventory: {blocking} blocking item(s) in {mode} mode "
            f"({row_blocking} row(s), {open_gaps} open capabilityGap(s))",
            file=sys.stderr,
        )
        for gap in report["gaps"]:
            if (args.strict and gap["status"] in FAILING_A6) or (
                not args.strict and gap["status"] in FAILING_A0
            ):
                who = f"{gap['model']}/" if gap["model"] else "application/"
                print(
                    f"  {gap['status']}: {who}{gap['operation']}/{gap['callSite']} "
                    f"({gap['ticket']})",
                    file=sys.stderr,
                )
        return 1
    if args.strict:
        print("android parity inventory: green in A6 strict mode")
    else:
        print(
            f"android parity inventory: green in A0 mode "
            f"({report['blockingA6']} blocking item(s) remain for A6: "
            f"{report['blockingA6'] - report['openCapabilityGaps']} row gap(s), "
            f"{report['openCapabilityGaps']} open capabilityGap(s))"
        )
    return 0


if __name__ == "__main__":
    sys.exit(main())
