#!/usr/bin/env python3
"""Check the model × capability × surface parity gate for the dedup roadmap.

The gate answers one question per row: is this capability exposed on this
surface for this model, and where is the evidence?  The data lives in
`docs/model-parity-surfaces.json`; accepted exceptions are declared in
`docs/model-parity-exceptions.md`; the capability inventory is cross-checked
against `docs/model-parity-1.2.json`, so the gate cannot drift away from the
matrix it consumes.

Two modes, as the dedup plan requires:

* ``--report`` prints the current gaps and readiness and always exits 0 for a
  structurally valid document.  It is the advisory CI command.
* ``--check`` exits 1 while any row is ``unknown`` or ``missing``.  It is the
  gate policy command: product dedup PRs do not start until it is green.

Both modes fail on a broken document (unknown status, missing evidence,
undeclared or unused exception, a stale exception scope, matrix drift) with
exit code 2, so a malformed gate can never look green by accident.

Usage::

    python scripts/model_parity_surfaces.py --report
    python scripts/model_parity_surfaces.py --report --json
    python scripts/model_parity_surfaces.py --check
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from collections import Counter, defaultdict
from pathlib import Path

try:
    from parity_sources import mask_test_source, rust_test_names
except ModuleNotFoundError:
    from scripts.parity_sources import mask_test_source, rust_test_names

ROOT = Path(__file__).resolve().parents[1]
DATA_PATH = ROOT / "docs/model-parity-surfaces.json"
MATRIX_PATH = ROOT / "docs/model-parity-1.2.json"
EXCEPTIONS_PATH = ROOT / "docs/model-parity-exceptions.md"

MATRIX_RELATIVE = "docs/model-parity-1.2.json"
EXCEPTIONS_RELATIVE = "docs/model-parity-exceptions.md"
SURFACES = ("desktop-reference", "desktop-session", "cli")
APPLICATION_SURFACES = ("desktop-reference", "desktop-session")
APPLICATION_CAPABILITIES = (
    "app:quick-presets-page",
    "app:profile-migration",
    "app:diagnostics-page",
    "app:device-identifier-privacy",
    "app:overview-comfort-power-cards",
)
STATUSES = ("verified", "missing", "exception", "unknown")
FAILING_STATUSES = ("unknown", "missing")
EVIDENCE_KINDS = ("matrix", "source", "test", "doc", "run", "fixture")
EXCEPTION_ID = re.compile(r"^EXC-\d{3}$")
ANDROID_REASON = "android"
GATE_POLICY = {
    "accepting": ["verified", "exception"],
    "blocking": ["missing", "unknown"],
    "command": "python scripts/model_parity_surfaces.py --check",
}
RUN_EVIDENCE_PATH = re.compile(
    r"^docs/evidence/[A-Za-z0-9._/-]+(?:-checks\.txt|-uia\.txt|-gate-windows\.txt|\.log)$"
)
RUN_EVIDENCE_ANCHOR = re.compile(r"^(?:PASS|FAIL)(?:\([^)]*\))? ")

SCHEMA_VERSION = 1

EXCEPTIONS_START = "<!-- parity-exceptions:start -->"
EXCEPTIONS_END = "<!-- parity-exceptions:end -->"
EXCEPTIONS_HEADER = ("id", "models", "capabilities", "surfaces", "reason", "evidence")


class GateError(Exception):
    """A structurally invalid gate document, matrix or exception registry."""


class Gate:
    """Loaded gate: the surface document, the matrix and the exception registry."""

    def __init__(self, root: Path):
        self.root = Path(root)
        self.data_path = self.root / DATA_PATH.relative_to(ROOT)
        self.matrix_path = self.root / MATRIX_PATH.relative_to(ROOT)
        self.exceptions_path = self.root / EXCEPTIONS_PATH.relative_to(ROOT)
        self.data = load_json(self.data_path)
        self.matrix = load_json(self.matrix_path)
        self.exceptions = load_exceptions(self.exceptions_path)
        self.errors: list[str] = []

    # -- public API -----------------------------------------------------

    def validate(self) -> list[str]:
        """Return every structural error in the gate; empty means valid."""
        self.errors = []
        self._live_sources = {}
        self._check_header()
        self._check_models()
        exceptions_by_id = self._check_exceptions_registry()
        self._check_exception_usage(exceptions_by_id)
        self._live_sources = None
        return self.errors

    def report(self) -> dict:
        """Machine-readable summary of the current state."""
        totals = Counter()
        by_surface = {surface: Counter() for surface in SURFACES}
        by_scope = defaultdict(Counter)
        failing = []
        exceptions_used = Counter()
        for scope, model, capability, cells in iter_capabilities(self.data):
            kind = "setting" if scope == "model" else "app"
            for surface, cell in cells.items():
                totals[cell["status"]] += 1
                by_surface[surface][cell["status"]] += 1
                by_scope[(scope, kind)][cell["status"]] += 1
                if cell["status"] in FAILING_STATUSES:
                    failing.append(
                        {
                            "scope": scope,
                            "model": model,
                            "capability": capability["id"],
                            "surface": surface,
                            "status": cell["status"],
                        }
                    )
                if cell["status"] == "exception":
                    exceptions_used[cell["exception"]] += 1
        total = sum(totals.values())
        acceptable = totals["verified"] + totals["exception"]
        return {
            "schemaVersion": self.data.get("schemaVersion"),
            "matrix": MATRIX_RELATIVE,
            "surfaces": list(SURFACES),
            "models": len(self.data.get("models", [])),
            "applicationCapabilities": len(self.data.get("application", [])),
            "capabilities": sum(
                1 for _scope, _model, _capability, _cells in iter_capabilities(self.data)
            ),
            "rows": total,
            "byStatus": {status: totals[status] for status in STATUSES},
            "bySurface": {
                surface: {status: by_surface[surface][status] for status in STATUSES}
                for surface in SURFACES
            },
            "byKind": {
                f"{scope}:{kind}": {status: counter[status] for status in STATUSES}
                for (scope, kind), counter in sorted(by_scope.items())
            },
            "exceptionsUsed": dict(sorted(exceptions_used.items())),
            "gaps": failing,
        }


# -- loading ---------------------------------------------------------------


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


def _root_of(path: Path) -> Path:
    for parent in path.parents:
        if (parent / "docs").is_dir() and (parent / "scripts").is_dir():
            return parent
    return path.parent


def iter_capabilities(data: dict):
    """Yield ``(scope, model, capability, cells)`` for every row group."""
    models = data.get("models")
    if not isinstance(models, list):
        raise GateError("models must be a list")
    for model in models:
        if not isinstance(model, dict) or not isinstance(model.get("code"), str):
            raise GateError("every model needs a string code")
        capabilities = model.get("capabilities")
        if not isinstance(capabilities, list):
            raise GateError(f"model {model['code']}: capabilities must be a list")
        for capability in capabilities:
            if not isinstance(capability, dict) or not isinstance(capability.get("id"), str):
                raise GateError(f"model {model['code']}: every capability needs a string id")
            yield "model", model["code"], capability, surface_cells(capability)
    application = data.get("application", [])
    if not isinstance(application, list):
        raise GateError("application must be a list")
    for capability in application:
        if not isinstance(capability, dict) or not isinstance(capability.get("id"), str):
            raise GateError("every application capability needs a string id")
        yield "application", None, capability, surface_cells(capability)


def surface_cells(capability: dict) -> dict:
    """Normalise a capability's surface cells to ``{name: cell dict}``."""
    cells = {}
    for surface in (*SURFACES,):
        if surface not in capability:
            continue
        raw = capability[surface]
        if isinstance(raw, str):
            cells[surface] = {"status": raw}
        elif isinstance(raw, dict):
            cell = dict(raw)
            cells[surface] = cell
        else:
            raise GateError(
                f"capability {capability['id']}: {surface} must be a status string or an object"
            )
    return cells


def load_exceptions(path: Path) -> list[dict]:
    try:
        text = path.read_text(encoding="utf-8")
    except OSError as error:
        raise GateError(f"cannot read {path.name}: {error}") from error
    if EXCEPTIONS_START not in text or EXCEPTIONS_END not in text:
        raise GateError(
            f"{path.name} needs the {EXCEPTIONS_START} and {EXCEPTIONS_END} markers"
        )
    block = text.split(EXCEPTIONS_START, 1)[1].split(EXCEPTIONS_END, 1)[0]
    rows = []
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
        rows.append(dict(zip(EXCEPTIONS_HEADER, cells, strict=True)))
    if not rows:
        raise GateError(f"{path.name}: the exception table is empty")
    return rows


# -- structural checks -----------------------------------------------------


def _check_header(self: Gate) -> None:
    data = self.data
    version = data.get("schemaVersion")
    if version != SCHEMA_VERSION:
        self.errors.append(f"schemaVersion must be {SCHEMA_VERSION}, found {version!r}")
    if data.get("matrix") != MATRIX_RELATIVE:
        self.errors.append(f"matrix must be {MATRIX_RELATIVE!r}")
    if data.get("exceptions") != EXCEPTIONS_RELATIVE:
        self.errors.append(f"exceptions must be {EXCEPTIONS_RELATIVE!r}")
    if tuple(data.get("surfaces", ())) != SURFACES:
        self.errors.append(f"surfaces must be exactly {list(SURFACES)}")
    policy = data.get("gatePolicy")
    if not isinstance(policy, dict):
        self.errors.append("gatePolicy must be an object")
    else:
        for key, expected in GATE_POLICY.items():
            if policy.get(key) != expected:
                self.errors.append(f"gatePolicy.{key} must be {expected!r}")
        accepting = set(policy.get("accepting") or [])
        blocking = set(policy.get("blocking") or [])
        if accepting & blocking:
            self.errors.append("gatePolicy accepting and blocking overlap")
        if accepting | blocking != set(STATUSES):
            self.errors.append(
                "gatePolicy accepting and blocking together must cover every status"
            )
    android = data.get("android")
    if not isinstance(android, dict) or android.get("status") != "excluded":
        self.errors.append("android must be documented as {status: excluded, reason: ...}")
    elif ANDROID_REASON not in str(android.get("reason", "")).lower():
        self.errors.append("the android exclusion reason must name android")


def _matrix_models(self: Gate) -> dict[str, dict]:
    models = self.matrix.get("models")
    if not isinstance(models, list) or not models:
        raise GateError(f"{MATRIX_RELATIVE}: models must be a non-empty list")
    by_code = {}
    for model in models:
        code = model.get("code")
        if not isinstance(code, str) or code in by_code:
            raise GateError(f"{MATRIX_RELATIVE}: duplicate or missing model code {code!r}")
        by_code[code] = model
    return by_code


def _check_models(self: Gate) -> None:
    matrix_models = self._matrix_models()
    models = self.data.get("models")
    if not isinstance(models, list):
        self.errors.append("models must be a list")
        return
    codes = []
    for model in models:
        if not isinstance(model, dict):
            self.errors.append("every model must be an object")
            continue
        code = model.get("code")
        if not isinstance(code, str):
            self.errors.append("every model needs a string code")
            continue
        codes.append(code)
        matrix_model = matrix_models.get(code)
        if matrix_model is None:
            self.errors.append(f"{code}: model is not in {MATRIX_RELATIVE}")
            continue
        self._check_backend(code, model, matrix_model)
        self._check_model_capabilities(code, model, matrix_model)
    if len(models) != len(matrix_models):
        self.errors.append(
            f"the gate has {len(models)} models, {MATRIX_RELATIVE} has {len(matrix_models)}"
        )
    duplicates = sorted(code for code, count in Counter(codes).items() if count > 1)
    if duplicates:
        self.errors.append(f"duplicate models: {', '.join(duplicates)}")
    if set(codes) != set(matrix_models):
        missing = sorted(set(matrix_models) - set(codes))
        extra = sorted(set(codes) - set(matrix_models))
        if missing:
            self.errors.append(f"models missing from the gate: {', '.join(missing)}")
        if extra:
            self.errors.append(f"models not in {MATRIX_RELATIVE}: {', '.join(extra)}")
    self._check_application()


def _check_backend(self: Gate, code: str, model: dict, matrix_model: dict) -> None:
    backend = model.get("backend")
    if not isinstance(backend, dict):
        self.errors.append(f"{code}: backend must be an object")
        return
    expected_ref = f"{MATRIX_RELATIVE}#{code}"
    if backend.get("matrix") != expected_ref:
        self.errors.append(f"{code}: backend.matrix must be {expected_ref!r}")
    expected_modules = matrix_model.get("modules", [])
    if backend.get("modules") != expected_modules:
        self.errors.append(f"{code}: backend.modules diverge from {MATRIX_RELATIVE}")
    expected_operations = [
        entry.get("operation") for entry in matrix_model.get("coreCoverage", [])
    ]
    if backend.get("operations") != expected_operations:
        self.errors.append(f"{code}: backend.operations diverge from coreCoverage")
    expected_variants = matrix_model.get("variants", [])
    if backend.get("variants") != expected_variants:
        self.errors.append(f"{code}: backend.variants diverge from the matrix")


def _check_model_capabilities(self: Gate, code: str, model: dict, matrix_model: dict) -> None:
    capabilities = model.get("capabilities")
    if not isinstance(capabilities, list):
        self.errors.append(f"{code}: capabilities must be a list")
        return
    expected = {}
    for group, ids in matrix_model.get("demoSettings", {}).items():
        expected[group] = list(ids)
    expected_rows = [
        (setting_id, group) for group, ids in expected.items() for setting_id in ids
    ]
    seen = []
    for capability in capabilities:
        if not isinstance(capability, dict) or not isinstance(capability.get("id"), str):
            self.errors.append(f"{code}: every capability needs a string id")
            continue
        capability_id = capability["id"]
        group = capability.get("group")
        seen.append((capability_id, group))
        if capability_id.startswith("setting:"):
            self.errors.append(f"{code}/{capability_id}: capability ids stay bare")
        if capability.get("kind") not in (None, "setting"):
            self.errors.append(f"{code}/{capability_id}: model capabilities are settings")
        self._check_cells(code, capability, SURFACES)
    if seen != expected_rows:
        missing = [row for row in expected_rows if row not in seen]
        extra = [row for row in seen if row not in expected_rows]
        if missing:
            self.errors.append(
                f"{code}: demoSettings rows missing from the gate: {missing[:6]}"
            )
        if extra:
            self.errors.append(
                f"{code}: gate rows absent from demoSettings: {extra[:6]}"
            )
    duplicates = sorted(
        capability_id
        for capability_id, count in Counter(capability_id for capability_id, _ in seen).items()
        if count > 1
    )
    if duplicates:
        self.errors.append(f"{code}: duplicate capability ids: {', '.join(duplicates)}")


def _check_application(self: Gate) -> None:
    application = self.data.get("application", [])
    if not isinstance(application, list):
        self.errors.append("application must be a list")
        return
    seen = []
    for capability in application:
        if not isinstance(capability, dict) or not isinstance(capability.get("id"), str):
            self.errors.append("every application capability needs a string id")
            continue
        capability_id = capability["id"]
        if not capability_id.startswith("app:"):
            self.errors.append(f"{capability_id}: application ids start with app:")
        if capability_id in seen:
            self.errors.append(f"duplicate application capability {capability_id}")
        seen.append(capability_id)
        self._check_cells(None, capability, APPLICATION_SURFACES)
    missing = [
        capability_id
        for capability_id in APPLICATION_CAPABILITIES
        if capability_id not in seen
    ]
    extra = [
        capability_id for capability_id in seen if capability_id not in APPLICATION_CAPABILITIES
    ]
    if missing:
        self.errors.append(f"application inventory is missing: {', '.join(missing)}")
    if extra:
        self.errors.append(f"unexpected application capabilities: {', '.join(extra)}")


def _check_cells(self: Gate, code: str | None, capability: dict, surfaces: tuple) -> None:
    capability_id = capability["id"]
    label = f"{code}/{capability_id}" if code else capability_id
    cells = surface_cells(capability)
    present = tuple(cell for cell in surfaces if cell in cells)
    if present != surfaces:
        self.errors.append(f"{label}: surfaces must be exactly {list(surfaces)}")
    known_keys = {"id", "group", "kind", "note", *surfaces}
    unexpected = sorted(key for key in capability if key not in known_keys)
    if unexpected:
        self.errors.append(f"{label}: unexpected surface(s) {unexpected}")
    if "exception" in capability:
        self.errors.append(f"{label}: the exception id belongs to the surface cell")
    for surface in present:
        cell = cells[surface]
        self._check_cell(label, surface, capability_id, code, cell)


def _check_cell(
    self: Gate, label: str, surface: str, capability_id: str, code: str | None, cell: dict
) -> None:
    status = cell.get("status")
    if status not in STATUSES:
        self.errors.append(f"{label}/{surface}: status {status!r} is not in {list(STATUSES)}")
        return
    evidence = cell.get("evidence", [])
    if not isinstance(evidence, list) or not all(isinstance(item, str) for item in evidence):
        self.errors.append(f"{label}/{surface}: evidence must be a list of strings")
        evidence = []
    if status in ("verified", "missing", "exception"):
        if not evidence:
            self.errors.append(f"{label}/{surface}: {status} needs evidence")
        for reference in evidence:
            error = self._resolve_evidence(reference, code, capability_id)
            if error:
                self.errors.append(f"{label}/{surface}: {error}")
        if (
            status == "verified"
            and surface != "desktop-reference"
            and not any(
                reference.startswith(("test:", "run:")) for reference in evidence
            )
        ):
            self.errors.append(
                f"{label}/{surface}: verified on a modular surface needs test: or run: "
                "evidence, not source/doc only"
            )
    elif evidence:
        self.errors.append(f"{label}/{surface}: unknown must not claim evidence")
    exception = cell.get("exception")
    if status == "exception":
        if not isinstance(exception, str) or not EXCEPTION_ID.match(exception):
            self.errors.append(f"{label}/{surface}: exception needs an EXC-NNN id")
    elif exception:
        self.errors.append(f"{label}/{surface}: exception is only valid with status exception")
    note = cell.get("note")
    if note is not None and not isinstance(note, str):
        self.errors.append(f"{label}/{surface}: note must be a string")


# -- evidence --------------------------------------------------------------


def _resolve_evidence(self: Gate, reference: str, code: str | None, capability_id: str) -> str | None:
    """Return an error message, or None when the reference resolves."""
    kind, _, rest = reference.partition(":")
    if kind not in EVIDENCE_KINDS or not rest:
        return f"evidence {reference!r} needs one of {list(EVIDENCE_KINDS)} and a target"
    if kind == "matrix":
        return self._resolve_matrix_evidence(rest, code, capability_id)
    path_text, _, anchor = rest.partition("::")
    if not path_text or "\\" in path_text or ".." in path_text.split("/") or Path(path_text).is_absolute():
        return f"evidence needs a repository-relative path: {path_text!r}"
    if kind == "run":
        return self._resolve_run_evidence(path_text, anchor)
    path = self.root / path_text
    if not path.is_file():
        return f"evidence target {path_text} does not exist"
    if not anchor:
        if kind in ("source", "test"):
            return f"{kind} evidence {path_text} needs an exact symbol after ::"
        return None
    try:
        # A matrix can cite the same test hundreds of times. Never reuse evidence across validations.
        cache = getattr(self, "_live_sources", None)
        if cache is None:
            cache = {}
        if path not in cache:
            cache[path] = path.read_text(encoding="utf-8")
        text = cache[path]
    except (OSError, UnicodeDecodeError) as error:
        return f"evidence target {path_text} is unreadable: {error}"
    if kind == "test":
        if path.suffix != ".rs" or anchor not in rust_test_names(text):
            return f"test evidence {path_text} does not contain a declared test {anchor!r}"
    elif kind == "source":
        if path.suffix == ".rs":
            if (path, "symbols") not in cache:
                cache[path, "symbols"] = mask_test_source(text, "rust")
            text = cache[path, "symbols"]
        if path.suffix != ".rs" or not anchor.isidentifier() or not re.search(
            rf"\b(?:fn|struct|const|enum|trait|type|static)\s+{re.escape(anchor)}\b", text
        ):
            return f"source evidence {path_text} does not contain symbol {anchor!r}"
    elif anchor not in text:
        return f"evidence target {path_text} does not contain {anchor!r}"
    return None


def _resolve_run_evidence(self: Gate, path_text: str, anchor: str) -> str | None:
    """A run reference must point at a committed run log line, not at a summary."""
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
    if anchor not in text.splitlines():
        return f"evidence target {path_text} does not contain {anchor!r}"
    return None


def _resolve_matrix_evidence(
    self: Gate, rest: str, code: str | None, capability_id: str
) -> str | None:
    path_text, separator, anchor = rest.partition("#")
    if not separator:
        return f"matrix evidence {rest!r} needs a #model anchor"
    if path_text != MATRIX_RELATIVE:
        return f"matrix evidence must point at {MATRIX_RELATIVE}"
    parts = [part for part in anchor.split("/") if part]
    if not parts:
        return f"matrix evidence {rest!r} needs a model code"
    anchor_code = parts[0]
    if code is not None and anchor_code != code:
        return f"matrix evidence names {anchor_code} on the {code} row"
    matrix_models = self._matrix_models()
    matrix_model = matrix_models.get(anchor_code)
    if matrix_model is None:
        return f"matrix evidence names unknown model {anchor_code}"
    field = parts[1:]
    if field and field[0] != "demoSettings":
        return f"matrix evidence {rest!r} only resolves demoSettings rows"
    demos = matrix_model.get("demoSettings", {})
    if len(field) == 1:
        if not any(capability_id in ids for ids in demos.values()):
            return f"matrix evidence: {anchor_code} does not list {capability_id}"
        return None
    if len(field) != 2 or field[1] not in demos:
        return f"matrix evidence {rest!r} needs demoSettings/<group>"
    if capability_id not in demos[field[1]]:
        return f"matrix evidence: {anchor_code} {field[1]} does not list {capability_id}"
    return None


# -- exceptions ------------------------------------------------------------


def _check_exceptions_registry(self: Gate) -> dict[str, dict]:
    declared: dict[str, dict] = {}
    matrix_models = self._matrix_models()
    for row in self.exceptions:
        exception_id = row["id"]
        if not EXCEPTION_ID.match(exception_id):
            self.errors.append(f"exception {exception_id!r} must match EXC-NNN")
            continue
        if exception_id in declared:
            self.errors.append(f"duplicate exception {exception_id}")
            continue
        models = parse_scope(row["models"])
        capabilities = parse_scope(row["capabilities"])
        surfaces = parse_scope(row["surfaces"])
        if not row["reason"].strip():
            self.errors.append(f"{exception_id}: a reason is required")
        if models is not None:
            unknown = sorted(set(models) - set(matrix_models))
            if unknown:
                self.errors.append(f"{exception_id}: unknown models {', '.join(unknown)}")
        if surfaces is not None:
            unknown = sorted(set(surfaces) - set(SURFACES))
            if unknown:
                self.errors.append(f"{exception_id}: unknown surfaces {', '.join(unknown)}")
        if capabilities is not None:
            bad = [
                capability
                for capability in capabilities
                if not re.match(r"^(setting|app):[A-Za-z0-9-]+$", capability)
            ]
            if bad:
                self.errors.append(f"{exception_id}: capabilities need setting:/app: ids: {bad}")
        evidence = [item.strip() for item in row["evidence"].split(";") if item.strip()]
        if not evidence:
            self.errors.append(f"{exception_id}: evidence is required")
        for reference in evidence:
            error = self._resolve_evidence(reference, None, None)
            if error:
                self.errors.append(f"{exception_id}: {error}")
        declared[exception_id] = {
            "models": models,
            "capabilities": capabilities,
            "surfaces": surfaces,
            "reason": row["reason"],
        }
    return declared


def parse_scope(value: str) -> list[str] | None:
    value = value.strip()
    if value == "all":
        return None
    items = [item.strip() for item in value.split(",") if item.strip()]
    if not items:
        raise GateError(f"scope {value!r} must be 'all' or a comma separated list")
    return items


def _check_exception_usage(self: Gate, declared: dict[str, dict]) -> None:
    used = defaultdict(list)
    for scope, model, capability, cells in iter_capabilities(self.data):
        for surface, cell in cells.items():
            if cell["status"] != "exception":
                continue
            exception_id = cell.get("exception")
            if not isinstance(exception_id, str):
                continue
            used[exception_id].append((scope, model, capability, surface))
            if exception_id not in declared:
                self.errors.append(
                    f"{capability['id']}/{surface}: exception {exception_id} is not declared "
                    f"in {EXCEPTIONS_PATH.name}"
                )
                continue
            rule = declared[exception_id]
            label = f"{model}/{capability['id']}/{surface}" if model else (
                f"{capability['id']}/{surface}"
            )
            capability_key = (
                f"setting:{capability['id']}" if scope == "model" else capability["id"]
            )
            if rule["models"] is not None and model is not None and model not in rule["models"]:
                self.errors.append(f"{label}: exception {exception_id} does not cover this model")
            if (
                rule["capabilities"] is not None
                and capability_key not in rule["capabilities"]
            ):
                self.errors.append(
                    f"{label}: exception {exception_id} does not cover this capability"
                )
            if rule["surfaces"] is not None and surface not in rule["surfaces"]:
                self.errors.append(
                    f"{label}: exception {exception_id} does not cover this surface"
                )
    for exception_id, rule in declared.items():
        rows = used[exception_id]
        if not rows:
            self.errors.append(
                f"exception {exception_id} is declared but never used ({rule['reason']})"
            )
            continue
        used_scopes = {
            "model": {model for _scope, model, _capability, _surface in rows if model is not None},
            "capability": {
                f"setting:{capability['id']}" if scope == "model" else capability["id"]
                for scope, _model, capability, _surface in rows
            },
            "surface": {surface for _scope, _model, _capability, surface in rows},
        }
        for dimension, key in (
            ("model", "models"),
            ("capability", "capabilities"),
            ("surface", "surfaces"),
        ):
            declared_values = rule[key]
            if declared_values is None:
                continue
            unused = [value for value in declared_values if value not in used_scopes[dimension]]
            if unused:
                self.errors.append(
                    f"exception {exception_id} declares {dimension}(s) no row uses: "
                    + ", ".join(unused)
                )


# -- bind the check functions to the Gate class ----------------------------

for _method_name in (
    "_check_header",
    "_matrix_models",
    "_check_models",
    "_check_backend",
    "_check_model_capabilities",
    "_check_application",
    "_check_cells",
    "_check_cell",
    "_resolve_evidence",
    "_resolve_run_evidence",
    "_resolve_matrix_evidence",
    "_check_exceptions_registry",
    "_check_exception_usage",
):
    setattr(Gate, _method_name, globals()[_method_name])


# -- CLI -------------------------------------------------------------------


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description="Model × capability × surface parity gate for the dedup roadmap."
    )
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--report", action="store_true", help="print gaps and readiness, exit 0")
    mode.add_argument(
        "--check", action="store_true", help="exit 1 while unknown/missing rows remain"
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
    total = report["rows"]
    acceptable = totals["verified"] + totals["exception"]
    readiness = 100.0 * acceptable / total if total else 0.0
    print("Parity surface gate")
    print(f"  data:      {DATA_PATH.relative_to(ROOT)}")
    print(f"  matrix:    {MATRIX_RELATIVE} ({report['models']} models)")
    print(f"  surfaces:  {', '.join(report['surfaces'])}")
    print("  android:   excluded (see docs/architecture/parity.md)")
    print()
    print(
        f"Rows: {total} ({report['capabilities']} capabilities: "
        f"{report['capabilities'] - report['applicationCapabilities']} model settings + "
        f"{report['applicationCapabilities']} application capabilities)"
    )
    print(f"Readiness: {acceptable}/{total} = {readiness:.1f}% (verified + exception)")
    for status in STATUSES:
        count = totals[status]
        share = 100.0 * count / total if total else 0.0
        print(f"  {status:10s} {count:5d}  {share:5.1f}%")
    print()
    print("By surface:")
    for surface, counts in report["bySurface"].items():
        parts = ", ".join(f"{status} {counts[status]}" for status in STATUSES)
        print(f"  {surface:16s} {parts}")
    print()
    print("Exceptions used:")
    for exception_id, count in report["exceptionsUsed"].items():
        print(f"  {exception_id:8s} {count} rows")
    gaps = report["gaps"]
    print()
    missing = [gap for gap in gaps if gap["status"] == "missing"]
    unknown = [gap for gap in gaps if gap["status"] == "unknown"]
    print(f"Blocking rows: {len(gaps)} (missing {len(missing)}, unknown {len(unknown)})")
    selected = gaps if max_gaps == 0 else gaps[:max_gaps]
    if selected:
        print("First blocking rows:")
        for gap in selected:
            who = f"{gap['model']}/" if gap["model"] else ""
            print(f"  {gap['status']:7s} {who}{gap['capability']}/{gap['surface']}")
        if len(selected) < len(gaps):
            print(f"  ... {len(gaps) - len(selected)} more")
    if total and acceptable < total:
        print()
        print("The gate is intentionally red until parity work fills the matrix:")
        print("see docs/architecture/parity.md and docs/model-parity-exceptions.md.")


def main(argv: list[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    try:
        gate = Gate(args.root)
        errors = gate.validate()
    except GateError as error:
        print(f"model parity surface gate: {error}", file=sys.stderr)
        return 2
    if errors:
        print(f"model parity surface gate: {len(errors)} structural error(s)", file=sys.stderr)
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
    blocking = len(report["gaps"])
    if blocking:
        print(
            f"model parity surface gate: {blocking} row(s) are unknown or missing "
            "without an accepted exception",
            file=sys.stderr,
        )
        for gap in report["gaps"][:20]:
            who = f"{gap['model']}/" if gap["model"] else ""
            print(f"  {gap['status']}: {who}{gap['capability']}/{gap['surface']}", file=sys.stderr)
        if blocking > 20:
            print(f"  ... {blocking - 20} more", file=sys.stderr)
        return 1
    print("model parity surface gate: green")
    return 0


if __name__ == "__main__":
    sys.exit(main())
