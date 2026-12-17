#!/usr/bin/env python3
"""Virtual-acceptance fixture and handoff contract for Android A6.1 (#465).

The committed Android matrix says which model capabilities are verified and
which are gaps.  This module defines the shared evidence format that model
tickets #466–#470 use for virtual acceptance over a virtual transport and the
real modular session/bridge:

* a fixture record names its model, capability, exact state variant, byte
  provenance, expected availability/read/write result and evidence boundary;
* expected bytes/results and the fixture origin point at reviewed oracles
  outside the code under test (legacy OpenSCL4/OpenSCQ30 sources, committed
  protocol references and documentation), never only at a mutable mock or at
  the implementation being exercised;
* a handoff payload carries exact matrix row and capabilityGap changes plus
  `test:path::symbol` evidence for the integrator, without letting a model
  ticket edit shared counters or the matrix.

The registry is `docs/model-parity-android-fixtures.json`.  Ticket #465 ships
the format, validator and an empty registry; each model ticket appends its own
records together with the implementing test that resolves the `test:`
reference.
"""

from __future__ import annotations

import importlib.util
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
FIXTURES_RELATIVE = "docs/model-parity-android-fixtures.json"
BASELINE_RELATIVE = "docs/model-parity-android-baseline.json"
FIXTURE_SCHEMA_VERSION = 1

PROVENANCE_KINDS = (
    "legacy_reference",
    "independent_reference",
    "reconstruction",
    "hardware_capture",
)
TWS_STATES = ("connected", "disconnected", "mixed", "unknown", "absent", "not_reported")
AVAILABILITY_STATES = ("Available", "ReadOnly", "Unavailable", "Absent")
READ_STATES = ("present", "absent", "unknown", "not_applicable")
WRITE_STATES = ("available", "refused", "not_applicable")
WRITE_OUTCOMES = (
    "Applied",
    "Accepted",
    "Unconfirmed",
    "RejectedBeforeFrame",
    "Unavailable",
    "NotApplicable",
)
BASIS_KINDS = ("source", "doc", "fixture", "matrix")
MAC_LITERAL = re.compile(r"(?<![0-9A-Fa-f:])(?:[0-9A-Fa-f]{2}:){5}[0-9A-Fa-f]{2}(?![0-9A-Fa-f:])")
PRIVATE_PATH = re.compile(r"(?i)(?:\b[a-z]:\\|/users/|/home/|\\\\users\\)")
TEST_TARGET_PREFIX = ("android/", "lib/", "core/", "transports/")
HANDOFF_TICKETS = ("#466", "#467", "#468", "#469", "#470")

_ANDROID_MODULE = None


def _android(root: Path):
    """Load sibling `model_parity_android.py` once for reference resolution."""
    global _ANDROID_MODULE
    if _ANDROID_MODULE is None:
        spec = importlib.util.spec_from_file_location(
            "model_parity_android_contract_gate",
            Path(__file__).with_name("model_parity_android.py"),
        )
        module = importlib.util.module_from_spec(spec)
        sys.modules[spec.name] = module
        spec.loader.exec_module(module)
        _ANDROID_MODULE = module
    return _ANDROID_MODULE.AndroidGate(Path(root))


def _registry_models(root: Path) -> dict[str, dict]:
    data = json.loads((Path(root) / "docs/model-parity-1.2.json").read_text(encoding="utf-8"))
    return {model["code"]: model for model in data["models"]}


def _model_capabilities(model: dict) -> set[str]:
    return {
        capability
        for ids in model.get("demoSettings", {}).values()
        for capability in ids
    }


def _require_string(errors: list[str], value, label: str) -> None:
    if not isinstance(value, str) or not value.strip():
        errors.append(f"{label} is required and must be a non-empty string")


def _check_no_private_literals(errors: list[str], record: dict) -> None:
    text = json.dumps(record, ensure_ascii=False)
    if MAC_LITERAL.search(text):
        errors.append("fixture contains a MAC-like literal; mask identifiers")
    if PRIVATE_PATH.search(text):
        errors.append("fixture contains a local absolute path; keep paths repository-relative")


def _check_oracle_reference(
    root: Path, gate, reference: str, label: str
) -> str | None:
    if not isinstance(reference, str) or not reference:
        return f"{label} must be a non-empty evidence reference"
    kind, separator, rest = reference.partition(":")
    if not separator or kind not in BASIS_KINDS:
        return f"{label} {reference!r} must use one of {list(BASIS_KINDS)}"
    path_text = rest.split("::", 1)[0].split("#", 1)[0]
    if kind == "source":
        if not path_text.startswith("lib/src/devices/"):
            return (
                f"{label} {reference!r} must point at legacy lib/src/devices source, "
                "outside the code under test and mutable mocks"
            )
    elif kind == "doc":
        if not (path_text.startswith("docs/") or path_text == "core/data/README.md"):
            return f"{label} {reference!r} must point at docs/ or core/data/README.md"
    elif kind == "fixture":
        if not (path_text.startswith("core/data/") or path_text.startswith("docs/")):
            return (
                f"{label} {reference!r} must point at a committed reference under "
                "core/data/ or docs/, not a mutable mock or test helper"
            )
    elif kind == "matrix":
        if path_text != "docs/model-parity-1.2.json":
            return f"{label} {reference!r} must point at docs/model-parity-1.2.json"
    error = gate._resolve_reference(reference)
    if error:
        return f"{label} {reference!r}: {error}"
    return None


def _validate_state(errors: list[str], state) -> None:
    if not isinstance(state, dict):
        errors.append("state must be an object")
        return
    allowed = {
        "variant", "lengthBytes", "firmware", "tws", "flags",
        "unknownOrAbsent", "bytesReference",
    }
    unexpected = sorted(set(state) - allowed)
    if unexpected:
        errors.append(f"state has unexpected field(s) {unexpected}")
    _require_string(errors, state.get("variant"), "state.variant")
    length = state.get("lengthBytes")
    if not isinstance(length, int) or isinstance(length, bool) or not (0 < length <= 4096):
        errors.append("state.lengthBytes must be an integer in 1..4096")
    _require_string(errors, state.get("firmware"), "state.firmware")
    if state.get("tws") not in TWS_STATES:
        errors.append(f"state.tws must be one of {list(TWS_STATES)}")
    flags = state.get("flags")
    if not isinstance(flags, dict) or not flags:
        errors.append("state.flags must be a non-empty object")
    else:
        for key, value in flags.items():
            if not isinstance(key, str) or not key.strip():
                errors.append("state.flags keys must be non-empty strings")
            if isinstance(value, (dict, list)):
                errors.append(f"state.flags[{key!r}] must be a scalar value")
    unknown = state.get("unknownOrAbsent")
    if not isinstance(unknown, list) or not all(
        isinstance(item, str) and item.strip() for item in unknown
    ):
        errors.append("state.unknownOrAbsent must be a list of non-empty strings")
    if "bytesReference" in state:
        _require_string(errors, state.get("bytesReference"), "state.bytesReference")


def _validate_provenance(errors: list[str], provenance, root: Path, gate) -> None:
    if not isinstance(provenance, dict):
        errors.append("provenance must be an object")
        return
    allowed = {
        "kind", "legacySource", "origin", "masking", "basis", "captureReference",
    }
    unexpected = sorted(set(provenance) - allowed)
    if unexpected:
        errors.append(f"provenance has unexpected field(s) {unexpected}")
    kind = provenance.get("kind")
    if kind not in PROVENANCE_KINDS:
        errors.append(f"provenance.kind must be one of {list(PROVENANCE_KINDS)}")
    legacy = provenance.get("legacySource")
    if not isinstance(legacy, dict):
        errors.append("provenance.legacySource must be an object")
    else:
        legacy_allowed = {"path", "symbol", "revision", "link"}
        unexpected = sorted(set(legacy) - legacy_allowed)
        if unexpected:
            errors.append(f"provenance.legacySource has unexpected field(s) {unexpected}")
        path_text = legacy.get("path")
        if not isinstance(path_text, str) or not path_text.startswith("lib/src/devices/"):
            errors.append(
                "provenance.legacySource.path must name a legacy lib/src/devices source"
            )
        else:
            path = Path(root) / path_text
            if not path.is_file():
                errors.append(f"provenance.legacySource.path {path_text!r} does not exist")
            else:
                symbol = legacy.get("symbol")
                if not isinstance(symbol, str) or not symbol.strip():
                    errors.append("provenance.legacySource.symbol is required")
                elif symbol not in path.read_text(encoding="utf-8", errors="replace"):
                    errors.append(
                        f"provenance.legacySource.symbol {symbol!r} is not in {path_text}"
                    )
        _require_string(errors, legacy.get("symbol"), "provenance.legacySource.symbol")
        _require_string(errors, legacy.get("revision"), "provenance.legacySource.revision")
        link = legacy.get("link")
        if not isinstance(link, str) or not re.match(r"^https://", link):
            errors.append("provenance.legacySource.link must be an https link")
    origin = provenance.get("origin")
    _require_string(errors, origin, "provenance.origin")
    _require_string(errors, provenance.get("masking"), "provenance.masking")
    if isinstance(origin, str):
        lowered = origin.lower()
        if kind != "reconstruction" and ("reconstruct" in lowered or "реконструк" in lowered):
            errors.append(
                "provenance reconstructs bytes but kind is not explicitly 'reconstruction'"
            )
    basis = provenance.get("basis")
    if not isinstance(basis, list) or not basis:
        errors.append("provenance.basis must be a non-empty list of oracle references")
    else:
        for index, reference in enumerate(basis):
            error = _check_oracle_reference(
                root, gate, reference, f"provenance.basis[{index}]"
            )
            if error:
                errors.append(error)
    capture = provenance.get("captureReference")
    if kind == "hardware_capture":
        _require_string(errors, capture, "provenance.captureReference (hardware capture)")
    elif capture is not None:
        _require_string(errors, capture, "provenance.captureReference")


def _validate_expected(errors: list[str], expected, root: Path, gate) -> None:
    if not isinstance(expected, dict):
        errors.append("expected must be an object")
        return
    allowed = {"availability", "read", "write", "basis"}
    unexpected = sorted(set(expected) - allowed)
    if unexpected:
        errors.append(f"expected has unexpected field(s) {unexpected}")
    availability = expected.get("availability")
    if not isinstance(availability, dict):
        errors.append("expected.availability must be an object")
    else:
        unexpected = sorted(set(availability) - {"state", "reason"})
        if unexpected:
            errors.append(f"expected.availability has unexpected field(s) {unexpected}")
        state = availability.get("state")
        if state not in AVAILABILITY_STATES:
            errors.append(
                f"expected.availability.state must be one of {list(AVAILABILITY_STATES)}"
            )
        reason = availability.get("reason")
        if state != "Available" and not (
            isinstance(reason, str) and reason.strip()
        ):
            errors.append(
                "expected.availability.reason is required when availability is not Available"
            )
        if "reason" in availability and not isinstance(reason, str):
            errors.append("expected.availability.reason must be a string")

    read = expected.get("read")
    if not isinstance(read, dict):
        errors.append("expected.read must be an object (state not_applicable when unused)")
    else:
        unexpected = sorted(set(read) - {"state", "value", "detail"})
        if unexpected:
            errors.append(f"expected.read has unexpected field(s) {unexpected}")
        state = read.get("state")
        if state not in READ_STATES:
            errors.append(f"expected.read.state must be one of {list(READ_STATES)}")
        if state == "present" and "value" not in read:
            errors.append("expected.read.value is required when read.state is present")
        if state in ("absent", "unknown", "not_applicable") and "value" in read:
            errors.append(
                f"expected.read.value must not be present when read.state is {state}"
            )
        if "detail" in read:
            _require_string(errors, read.get("detail"), "expected.read.detail")

    write = expected.get("write")
    if not isinstance(write, dict):
        errors.append("expected.write must be an object (state not_applicable when unused)")
    else:
        unexpected = sorted(
            set(write)
            - {"state", "command", "outboundBody", "outcome", "stateAfter", "detail"}
        )
        if unexpected:
            errors.append(f"expected.write has unexpected field(s) {unexpected}")
        state = write.get("state")
        if state not in WRITE_STATES:
            errors.append(f"expected.write.state must be one of {list(WRITE_STATES)}")
        outcome = write.get("outcome")
        if outcome not in WRITE_OUTCOMES:
            errors.append(
                f"expected.write.outcome must be one of {list(WRITE_OUTCOMES)}"
            )
        body = write.get("outboundBody")
        if body is not None and (
            not isinstance(body, list)
            or not body
            or not all(
                isinstance(byte, int)
                and not isinstance(byte, bool)
                and 0 <= byte <= 255
                for byte in body
            )
        ):
            errors.append("expected.write.outboundBody must be a non-empty byte list or null")
        command = write.get("command")
        if command is not None and (
            not isinstance(command, str)
            or not re.fullmatch(r"[0-9A-Fa-f]{2} [0-9A-Fa-f]{2}", command)
        ):
            errors.append("expected.write.command must be two hex bytes like '01 86' or null")
        if state == "not_applicable":
            if outcome != "NotApplicable":
                errors.append(
                    "expected.write.outcome must be NotApplicable when write.state is not_applicable"
                )
            if body:
                errors.append(
                    "expected.write.outboundBody must be null/empty when write is not_applicable"
                )
        elif state == "refused":
            if outcome not in ("RejectedBeforeFrame", "Unavailable"):
                errors.append(
                    "a refused write must report RejectedBeforeFrame or Unavailable before any frame"
                )
            if body:
                errors.append(
                    "expected.write.outboundBody must be null/empty for a refusal before a frame"
                )
        elif state == "available":
            if outcome not in ("Applied", "Accepted", "Unconfirmed"):
                errors.append(
                    "an available write outcome must be Applied, Accepted or Unconfirmed"
                )
            if not body:
                errors.append(
                    "expected.write.outboundBody is required for an available write"
                )
            if command is None:
                errors.append("expected.write.command is required for an available write")
            if outcome == "Applied" and not write.get("stateAfter"):
                errors.append(
                    "expected.write.stateAfter is required when the write is Applied"
                )
        if "stateAfter" in write and not isinstance(
            write.get("stateAfter"), (dict, str)
        ):
            errors.append("expected.write.stateAfter must be an object or string")
        if "detail" in write:
            _require_string(errors, write.get("detail"), "expected.write.detail")

    basis = expected.get("basis")
    if not isinstance(basis, list) or not basis:
        errors.append("expected.basis must be a non-empty list of oracle references")
    else:
        for index, reference in enumerate(basis):
            error = _check_oracle_reference(
                root, gate, reference, f"expected.basis[{index}]"
            )
            if error:
                errors.append(error)


def validate_fixture_record(record, root: Path = ROOT) -> list[str]:
    """Return every contract error for one fixture record; empty means valid."""
    errors: list[str] = []
    root = Path(root)
    if not isinstance(record, dict):
        return ["fixture record must be a JSON object"]
    _check_no_private_literals(errors, record)
    allowed = {
        "id", "model", "capability", "state", "provenance", "expected",
        "evidenceBoundary", "test", "notes",
    }
    unexpected = sorted(set(record) - allowed)
    if unexpected:
        errors.append(f"fixture has unexpected field(s) {unexpected}")
    fixture_id = record.get("id")
    if not isinstance(fixture_id, str) or not re.fullmatch(
        r"[A-Za-z0-9][A-Za-z0-9._-]+", fixture_id
    ):
        errors.append("fixture id must match [A-Za-z0-9][A-Za-z0-9._-]+")
    model_code = record.get("model")
    registry = _registry_models(root)
    registry_model = registry.get(model_code)
    if registry_model is None:
        errors.append(f"fixture model {model_code!r} is not in docs/model-parity-1.2.json")
    capability = record.get("capability")
    if not isinstance(capability, str) or not capability.strip():
        errors.append("fixture capability is required")
    elif registry_model is not None and capability not in _model_capabilities(registry_model):
        errors.append(
            f"fixture capability {capability!r} is not in {model_code}'s demoSettings"
        )
    gate = _android(root)
    _validate_state(errors, record.get("state"))
    _validate_provenance(errors, record.get("provenance"), root, gate)
    _validate_expected(errors, record.get("expected"), root, gate)
    boundary = record.get("evidenceBoundary")
    _require_string(errors, boundary, "evidenceBoundary")
    kind = record.get("provenance", {}).get("kind") if isinstance(
        record.get("provenance"), dict
    ) else None
    if isinstance(boundary, str):
        lowered = boundary.lower()
        if kind != "hardware_capture" and not any(
            marker in lowered
            for marker in (
                "not a hardware capture",
                "not hardware capture",
                "not a physical capture",
                "не является аппаратным захватом",
                "не аппаратный захват",
                "не является аппаратным измерением",
            )
        ):
            errors.append(
                "evidenceBoundary must explicitly say a non-hardware fixture is not a hardware capture"
            )
    test = record.get("test")
    if not isinstance(test, str) or not test.startswith("test:"):
        errors.append("fixture test must be a test:path::symbol reference")
    else:
        error = gate._resolve_reference(test)
        if error:
            errors.append(f"fixture test reference: {error}")
        else:
            path_text = test[len("test:"):].split("::", 1)[0]
            if not path_text.startswith(TEST_TARGET_PREFIX):
                errors.append(
                    "fixture test must be an implementing repository test, not docs or scripts"
                )
    if "notes" in record:
        _require_string(errors, record.get("notes"), "fixture notes")
    return errors


def validate_fixture_registry_data(registry, root: Path = ROOT) -> list[str]:
    errors: list[str] = []
    run_root = Path(root)
    if not isinstance(registry, dict):
        return ["fixture registry must be a JSON object"]
    if registry.get("schemaVersion") != FIXTURE_SCHEMA_VERSION:
        errors.append(f"fixture registry schemaVersion must be {FIXTURE_SCHEMA_VERSION}")
    unexpected = sorted(set(registry) - {"schemaVersion", "description", "fixtures"})
    if unexpected:
        errors.append(f"fixture registry has unexpected field(s) {unexpected}")
    if "description" in registry:
        _require_string(errors, registry.get("description"), "fixture registry description")
    fixtures = registry.get("fixtures")
    if not isinstance(fixtures, list):
        errors.append("fixture registry fixtures must be a list")
        return errors
    seen: set[str] = set()
    for index, record in enumerate(fixtures):
        label = f"fixtures[{index}]"
        if isinstance(record, dict) and isinstance(record.get("id"), str):
            label += f" ({record['id']})"
        for error in validate_fixture_record(record, run_root):
            errors.append(f"{label}: {error}")
        if isinstance(record, dict) and isinstance(record.get("id"), str):
            if record["id"] in seen:
                errors.append(f"{label}: duplicate fixture id {record['id']!r}")
            seen.add(record["id"])
    return errors


def validate_fixture_registry(root: Path = ROOT, path: Path | None = None) -> list[str]:
    root = Path(root)
    fixture_path = Path(path) if path is not None else root / FIXTURES_RELATIVE
    try:
        registry = json.loads(fixture_path.read_text(encoding="utf-8"))
    except OSError as error:
        return [f"cannot read {fixture_path}: {error}"]
    except json.JSONDecodeError as error:
        return [f"{fixture_path} is not valid JSON: {error}"]
    return validate_fixture_registry_data(registry, root)


def _fixture_ids(root: Path) -> set[str]:
    path = Path(root) / FIXTURES_RELATIVE
    try:
        registry = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        return set()
    fixtures = registry.get("fixtures", [])
    if not isinstance(fixtures, list):
        return set()
    return {
        record["id"]
        for record in fixtures
        if isinstance(record, dict) and isinstance(record.get("id"), str)
    }


def validate_handoff(payload, root: Path = ROOT) -> list[str]:
    """Validate one ticket's structured matrix/fixture handoff to #471."""
    root = Path(root)
    errors: list[str] = []
    if not isinstance(payload, dict):
        return ["handoff must be a JSON object"]
    unexpected = sorted(
        set(payload) - {"ticket", "contractSha", "models", "fixtures", "notes"}
    )
    if unexpected:
        errors.append(f"handoff has unexpected field(s) {unexpected}")
    gate = _android(root)
    data = gate.data
    ticket = payload.get("ticket")
    if not isinstance(ticket, str) or not _ANDROID_MODULE.TICKET.match(ticket):
        errors.append("handoff ticket must be #NNN")
    elif ticket not in data.get("tickets", {}) and ticket not in HANDOFF_TICKETS:
        errors.append(f"handoff ticket {ticket} is not declared in matrix tickets")
    contract_sha = payload.get("contractSha")
    if not isinstance(contract_sha, str) or not _ANDROID_MODULE.COMMIT_SHA.match(contract_sha):
        errors.append("handoff contractSha must be a 40-char lowercase commit SHA")
    models_by_code = {model["code"]: model for model in data.get("models", [])}
    models_payload = payload.get("models")
    if not isinstance(models_payload, list) or not models_payload:
        errors.append("handoff models must be a non-empty list")
        models_payload = []
    for index, model_payload in enumerate(models_payload):
        label = f"models[{index}]"
        if not isinstance(model_payload, dict):
            errors.append(f"{label} must be an object")
            continue
        unexpected = sorted(
            set(model_payload) - {"code", "rows", "capabilityGaps", "notes"}
        )
        if unexpected:
            errors.append(f"{label} has unexpected field(s) {unexpected}")
        code = model_payload.get("code")
        label = f"{label} ({code})"
        model = models_by_code.get(code)
        if model is None:
            errors.append(f"{label}: unknown model code")
            continue
        current_rows = {
            (row.get("operation"), row.get("callSite")): row
            for row in model.get("rows", [])
        }
        rows_payload = model_payload.get("rows", [])
        if not isinstance(rows_payload, list):
            errors.append(f"{label}: rows must be a list")
            rows_payload = []
        if not rows_payload and not model_payload.get("capabilityGaps"):
            errors.append(f"{label}: handoff names no row or capabilityGap change")
        for row_index, row_payload in enumerate(rows_payload):
            row_label = f"{label}.rows[{row_index}]"
            if not isinstance(row_payload, dict):
                errors.append(f"{row_label}: must be an object")
                continue
            unexpected = sorted(
                set(row_payload)
                - {"operation", "callSite", "status", "evidence", "newPath", "notes"}
            )
            if unexpected:
                errors.append(f"{row_label}: unexpected field(s) {unexpected}")
            key = (row_payload.get("operation"), row_payload.get("callSite"))
            current = current_rows.get(key)
            if current is None:
                errors.append(
                    f"{row_label}: no matrix row for operation/callSite {key!r}"
                )
                continue
            row_label = f"{code}/{key[0]}/{key[1]}"
            if row_payload.get("status") != "verified":
                errors.append(f"{row_label}: handoff may only close a row to verified")
            if current.get("status") not in ("gap", "verified"):
                errors.append(
                    f"{row_label}: current status {current.get('status')!r} is not gap/verified"
                )
            evidence = row_payload.get("evidence")
            if not isinstance(evidence, list) or not evidence or not all(
                isinstance(item, str) for item in evidence
            ):
                errors.append(f"{row_label}: evidence must be a non-empty list of references")
                evidence = []
            if not any(item.startswith("test:") for item in evidence):
                errors.append(f"{row_label}: handoff evidence needs at least one test: reference")
            for reference in evidence:
                if not reference.startswith(("test:", "run:")):
                    errors.append(
                        f"{row_label}: handoff evidence {reference!r} must be test: or run:"
                    )
                    continue
                if reference.startswith("test:"):
                    path_text = reference[len("test:"):].split("::", 1)[0]
                    if not path_text.startswith(TEST_TARGET_PREFIX):
                        errors.append(
                            f"{row_label}: test {reference!r} is not an implementing repository test"
                        )
                        continue
                error = gate._resolve_reference(reference)
                if error:
                    errors.append(f"{row_label}: {error}")
            if "newPath" in row_payload:
                _require_string(errors, row_payload.get("newPath"), f"{row_label}.newPath")
        current_gaps = {
            entry.get("capability"): entry for entry in model.get("capabilityGaps", [])
        }
        gaps_payload = model_payload.get("capabilityGaps", [])
        if not isinstance(gaps_payload, list):
            errors.append(f"{label}: capabilityGaps must be a list")
            gaps_payload = []
        for gap_index, gap_payload in enumerate(gaps_payload):
            gap_label = f"{label}.capabilityGaps[{gap_index}]"
            if not isinstance(gap_payload, dict):
                errors.append(f"{gap_label}: must be an object")
                continue
            unexpected = sorted(
                set(gap_payload) - {"capability", "status", "evidence", "reason", "notes"}
            )
            if unexpected:
                errors.append(f"{gap_label}: unexpected field(s) {unexpected}")
            capability = gap_payload.get("capability")
            current = current_gaps.get(capability)
            if current is None:
                errors.append(
                    f"{gap_label}: {capability!r} is not in {code}'s capabilityGaps"
                )
                continue
            gap_label = f"{code}/{capability} capabilityGap"
            if gap_payload.get("status") != "resolved":
                errors.append(f"{gap_label}: handoff may only resolve a capabilityGap")
            if current.get("status") not in ("gap", "resolved"):
                errors.append(
                    f"{gap_label}: current status {current.get('status')!r} is not gap/resolved"
                )
            evidence = gap_payload.get("evidence")
            if not isinstance(evidence, list) or not evidence or not all(
                isinstance(item, str) for item in evidence
            ):
                errors.append(f"{gap_label}: evidence must be a non-empty list of references")
                evidence = []
            if not any(item.startswith("test:") for item in evidence):
                errors.append(f"{gap_label}: handoff evidence needs at least one test: reference")
            for reference in evidence:
                if not reference.startswith(("test:", "run:")):
                    errors.append(
                        f"{gap_label}: handoff evidence {reference!r} must be test: or run:"
                    )
                    continue
                if reference.startswith("test:"):
                    path_text = reference[len("test:"):].split("::", 1)[0]
                    if not path_text.startswith(TEST_TARGET_PREFIX):
                        errors.append(
                            f"{gap_label}: test {reference!r} is not an implementing repository test"
                        )
                        continue
                error = gate._resolve_reference(reference)
                if error:
                    errors.append(f"{gap_label}: {error}")
    fixtures = payload.get("fixtures", [])
    if not isinstance(fixtures, list) or not all(
        isinstance(item, str) and item for item in fixtures
    ):
        errors.append("handoff fixtures must be a list of fixture ids")
    else:
        declared = _fixture_ids(root)
        for fixture_id in fixtures:
            if fixture_id not in declared:
                errors.append(
                    f"handoff fixture {fixture_id!r} is not declared in {FIXTURES_RELATIVE}"
                )
    if "notes" in payload:
        _require_string(errors, payload.get("notes"), "handoff notes")
    return errors
