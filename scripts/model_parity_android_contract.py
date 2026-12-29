#!/usr/bin/env python3
"""Virtual-acceptance fixture and handoff contract for Android A6.1 (#465).

The committed Android matrix says which model capabilities are verified and
which are gaps.  This module defines the shared evidence format that model
tickets #466–#470 use for virtual acceptance over a virtual transport and the
real modular session/bridge:

* a fixture record names its model, capability, exact state variant, byte
  provenance, expected availability/read/write result and evidence boundary;
* `state.lengthBytes` is always the decoded `01 01` state body length, not the
  full frame length. A fixture for a model with a committed binary state
  oracle (A3909, A3951, A3955) must name that file in `state.bytesReference`;
  the validator independently decodes the complete inbound frame, checks its
  header, command, full-frame length field and additive checksum, and requires
  the decoded body length to equal `state.lengthBytes`;
* expected bytes/results and the fixture origin point at reviewed oracles
  outside the code under test and outside documents owned by the same ticket:
  only legacy `lib/src/devices/` sources, an allowlist of independent protocol
  references under `core/data/` and legacy history/protocol docs, never a
  mutable mock, implementation code or arbitrary `docs/` file;
* ACK-only outcomes (`Accepted`/`Unconfirmed`) and unknown read semantics are
  allowed only for A3955 `immersiveExperience` when Available; its
  Unavailable/ReadOnly/Absent variants use absent/not_applicable reads and a
  matching refusal/not_applicable without inventing a value. Every other
  capability must confirm its write with `Applied`/`AlreadyInState` and a
  `stateAfter`, or an explicit refused-before-frame result; availability, read
  and write states must agree, and serial numbers/MACs/local paths are not
  published in fixtures;
* a handoff payload carries exact matrix row and capabilityGap changes plus
  `test:path::symbol` evidence for the integrator, without letting a model
  ticket edit shared counters or the matrix.

The registry is `docs/model-parity-android-fixtures.json`.  Ticket #465 ships
the format, validator and an empty registry; each model ticket appends its own
records together with the implementing test that resolves the `test:`
reference.
"""

from __future__ import annotations

import hashlib
import importlib.util
import json
import os
import re
import subprocess
import sys
from functools import lru_cache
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
    "AlreadyInState",
    "Accepted",
    "Unconfirmed",
    "RejectedBeforeFrame",
    "Unavailable",
    "NotApplicable",
)
BASIS_KINDS = ("source", "doc", "fixture", "matrix")
MAC_LITERAL = re.compile(r"(?<![0-9A-Fa-f:])(?:[0-9A-Fa-f]{2}:){5}[0-9A-Fa-f]{2}(?![0-9A-Fa-f:])")
PRIVATE_PATH = re.compile(r"(?i)(?:\b[a-z]:\\|/users/|/home/|\\\\users\\\\)")
SERIAL_LITERAL = re.compile(r"\b(?=[A-Z0-9]*[0-9])(?=[A-Z0-9]*[A-Z])[A-Z0-9]{16}\b")
TEST_TARGET_PREFIX = ("android/", "lib/", "core/", "transports/")
HANDOFF_TICKETS = ("#466", "#467", "#468", "#469", "#470")
ACK_ONLY_MODEL = "A3955"
ACK_ONLY_CAPABILITY = "immersiveExperience"
PRIVACY_EXCLUDED_CAPABILITIES = ("serialNumber", "caseSerialNumber")
ORACLE_BASE_SHA = "a99bef6b27600aa73ad2cc84cb3f943760656cf9"
ORACLE_DOC_PATHS = (
    "core/data/README.md",
    "docs/device-development.md",
    "docs/history/upstream.md",
)
ORACLE_CORE_DATA_FILES = (
    'README.md', 'a3004-a3005-a3033-reference.json', 'a3004-pilot-state.bin', 'a3005-peers-after-forget.bin',
    'a3005-peers-page-1.bin', 'a3005-peers-page-2.bin', 'a3005-pilot-state.bin', 'a3027-state.bin',
    'a3028-a3029-mode-reference.json', 'a3030-state.bin', 'a3031-identity.bin', 'a3031-state.bin',
    'a3033-pilot-state.bin', 'a3035-a3040-peers-after-forget.bin', 'a3035-a3040-peers-page-1.bin', 'a3035-a3040-peers-page-2.bin',
    'a3035-a3040-peers-reference.json', 'a3035-state-reference.bin', 'a3040-state-reference.bin', 'a3062-dual-connections-after-forget.bin',
    'a3062-dual-connections.bin', 'a3062-eq-before.bin', 'a3062-eq-custom.bin', 'a3062-eq-write.bin',
    'a3062-mode-noise-canceling.bin', 'a3062-mode-normal.bin', 'a3062-mode-transparency.bin', 'a3062-pilot-state.bin',
    'a3116-old-firmware-state.bin', 'a3116-pilot-state.bin', 'a3116-state-reference.json', 'a3116-voice-prompt-off.bin',
    'a3116-voice-prompt-on.bin', 'a3330-a3388-a3876-d1101-peers-after-forget.bin', 'a3330-a3388-a3876-d1101-peers-page-1.bin', 'a3330-a3388-a3876-d1101-peers-page-2.bin',
    'a3330-paired-state.bin', 'a3388-paired-state.bin', 'a3876-paired-state.bin', 'a3909-identity.bin',
    'a3909-state.bin', 'a3926-identity.bin', 'a3926-state.bin', 'a3930-identity.bin',
    'a3930-ldac.bin', 'a3930-state.bin', 'a3931-a3935-state-reference.json', 'a3933-a3939-state-reference.json',
    'a3936-pilot-state.bin', 'a3944-a3945-a3948-a3959-state-reference.json', 'a3944-pilot-state.bin', 'a3945-pilot-state.bin',
    'a3947-eq-write.bin', 'a3947-pilot-state.bin', 'a3948-pilot-state.bin', 'a3949-gaming-off.bin',
    'a3949-gaming-on.bin', 'a3949-pilot-state.bin', 'a3951-identity.bin', 'a3951-ldac.bin',
    'a3951-state.bin', 'a3952-pilot-state.bin', 'a3953-pilot-state.bin', 'a3954-legacy-state.bin',
    'a3954-peers-after-forget.bin', 'a3954-peers-page-1.bin', 'a3954-peers-page-2.bin', 'a3954-peers-reference.json',
    'a3954-pilot-state.bin', 'a3955-eq-write.bin', 'a3955-pilot-state.bin', 'a3957-pilot-state.bin',
    'a3959-gaming-unavailable-state.bin', 'a3959-pilot-state.bin', 'a3968-pilot-state.bin', 'conformance.json',
    'd1101-paired-state.bin', 'd1202-peers-after-forget.bin', 'd1202-peers-page-1.bin', 'd1202-peers-page-2.bin',
    'd1202-pilot-state.bin', 'd1202c-pilot-state.bin', 'd1301-alarms-after-delete.bin', 'd1301-alarms-changed.bin',
    'd1301-alarms-empty.bin', 'd1301-alarms-filled.bin', 'd1301-auto-stop-timer-enabled.bin', 'd1301-auto-stop-timer.bin',
    'd1301-post-sleep-keep.bin', 'd1301-post-sleep-pause.bin', 'd1301-post-sleep-play-local.bin', 'd1301-sleep-reference.json',
)
ORACLE_FIXTURE_PATHS = tuple(
    f"core/data/{name}" for name in ORACLE_CORE_DATA_FILES
) + (
    "docs/model-parity-android-legacy-demo.json",
)
STATE_BINARY_ORACLES = {
    "A3909": "core/data/a3909-state.bin",
    "A3951": "core/data/a3951-state.bin",
    "A3955": "core/data/a3955-pilot-state.bin",
}
_PINNED_BINARY_ORACLES = frozenset(
    f"core/data/{name}" for name in ORACLE_CORE_DATA_FILES if name.endswith(".bin")
)
_STATE_FRAME_OVERHEAD_BYTES = 10
_STATE_FRAME_HEADER_AND_COMMAND_SIZE = 9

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
    if SERIAL_LITERAL.search(text):
        errors.append(
            "fixture contains a serial-like literal; identifiers must be masked or replaced"
        )


def _exact_oracle_anchor_error(
    root: Path, kind: str, path_text: str, anchor: str, label: str
) -> str | None:
    path = Path(root) / path_text
    if not anchor or anchor != anchor.strip() or "\n" in anchor or "\r" in anchor:
        return f"{label} {kind}:{path_text} needs a non-empty exact ::anchor"
    if len(anchor) < 6:
        return (
            f"{label} {kind}:{path_text}::{anchor} anchor is too short; use an exact "
            "heading/line for doc or exact top-level JSON key for fixture"
        )
    if not path.is_file():
        return f"{label} {kind}:{path_text} does not exist"
    if kind == "doc":
        try:
            doc_text = path.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError) as error:
            return f"{label} doc:{path_text} is unreadable: {error}"
        exact = {line.strip() for line in doc_text.splitlines() if line.strip()}
        headings = {
            line.strip().lstrip("#").strip()
            for line in doc_text.splitlines()
            if line.strip().startswith("#")
        }
        if anchor not in exact and anchor not in headings:
            return (
                f"{label} {kind}:{path_text}::{anchor} must equal an exact heading "
                "or line, not a substring"
            )
        return None
    if kind == "fixture":
        if path.suffix.lower() == ".json":
            try:
                payload = json.loads(path.read_text(encoding="utf-8"))
            except (OSError, UnicodeDecodeError, json.JSONDecodeError) as error:
                return f"{label} fixture:{path_text} is unreadable JSON: {error}"
            if not isinstance(payload, dict) or anchor not in payload:
                return (
                    f"{label} fixture:{path_text}::{anchor} must be an exact "
                    "top-level JSON key, not a substring"
                )
            return None
        try:
            ref_text = path.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError):
            return (
                f"{label} fixture:{path_text} needs a JSON top-level key anchor; "
                "binary/opaque fixtures cannot use a substring anchor"
            )
        if anchor not in {line.strip() for line in ref_text.splitlines() if line.strip()}:
            return (
                f"{label} fixture:{path_text}::{anchor} must equal an exact text line, "
                "not a substring"
            )
        return None
    return None


def _check_oracle_reference(
    root: Path, gate, reference: str, label: str
) -> str | None:
    if not isinstance(reference, str) or not reference:
        return f"{label} must be a non-empty evidence reference"
    kind, separator, rest = reference.partition(":")
    if not separator or kind not in BASIS_KINDS:
        return f"{label} {reference!r} must use one of {list(BASIS_KINDS)}"
    path_text, anchor_separator, anchor = rest.partition("::")
    if kind == "source":
        if not path_text.startswith("lib/src/devices/"):
            return (
                f"{label} {reference!r} must point at legacy lib/src/devices source, "
                "outside the code under test and mutable mocks"
            )
        if not (Path(root) / path_text).is_file():
            error = resolve_historical_source(
                root, path_text, anchor or None, None
            )
            if error:
                return f"{label} {reference!r}: {error}"
            return None
    elif kind == "doc":
        if path_text not in ORACLE_DOC_PATHS:
            return (
                f"{label} {reference!r} must point at a pinned independent oracle doc "
                f"{list(ORACLE_DOC_PATHS)}; ticket-owned docs are not an oracle"
            )
        if not anchor_separator:
            return f"{label} {kind}:{path_text} needs an exact ::anchor"
        anchor_error = _exact_oracle_anchor_error(root, kind, path_text, anchor, label)
        if anchor_error:
            return anchor_error
    elif kind == "fixture":
        if path_text not in ORACLE_FIXTURE_PATHS:
            return (
                f"{label} {reference!r} must point at a pinned BASE oracle fixture "
                "(existing core/data/ or the legacy-demo snapshot); new oracle files "
                "are admitted only by integrator/review, not by a ticket"
            )
        if not anchor_separator:
            return f"{label} {kind}:{path_text} needs an exact ::anchor"
        anchor_error = _exact_oracle_anchor_error(root, kind, path_text, anchor, label)
        if anchor_error:
            return anchor_error
    elif kind == "matrix":
        if path_text != "docs/model-parity-1.2.json":
            return f"{label} {reference!r} must point at docs/model-parity-1.2.json"
    error = gate._resolve_reference(reference)
    if error:
        return f"{label} {reference!r}: {error}"
    return None


def _decode_state_frame(frame: bytes) -> tuple[bytes | None, str | None]:
    """Decode one complete inbound `01 01` state frame.

    The Soundcore frame stores the full frame length (header, command, length
    field, body and checksum) at bytes 7..9; `state.lengthBytes` is the decoded
    body length, which excludes those ten overhead bytes.
    """
    if len(frame) < _STATE_FRAME_OVERHEAD_BYTES + 1:
        return None, "is too short to be a complete 01 01 state frame"
    if frame[:5] != bytes((0x09, 0xFF, 0x00, 0x00, 0x01)):
        return (
            None,
            "does not start with the inbound 09 FF 00 00 01 header of a "
            "01 01 state frame",
        )
    if frame[5:7] != bytes((0x01, 0x01)):
        return (
            None,
            f"is not a 01 01 state frame (command {frame[5]:02X} {frame[6]:02X})",
        )
    declared_frame_length = int.from_bytes(frame[7:9], "little")
    if declared_frame_length != len(frame):
        return (
            None,
            f"declares a {declared_frame_length}-byte frame length but the "
            f"binary has {len(frame)} bytes",
        )
    checksum = sum(frame[:-1]) & 0xFF
    if checksum != frame[-1]:
        return (
            None,
            f"has an invalid additive checksum (stored {frame[-1]:02X}, "
            f"computed {checksum:02X})",
        )
    return frame[_STATE_FRAME_HEADER_AND_COMMAND_SIZE:-1], None


def _validate_bytes_reference(
    errors: list[str], reference: str, length, root: Path
) -> None:
    if (
        not reference.startswith("core/data/")
        or "\\" in reference
        or reference.startswith("/")
        or ":" in reference
        or any(part in ("", ".", "..") for part in reference.split("/"))
    ):
        errors.append(
            f"state.bytesReference {reference!r} must be a repository-relative "
            "core/data/ path without parent traversal"
        )
        return
    if reference not in _PINNED_BINARY_ORACLES:
        errors.append(
            f"state.bytesReference {reference!r} must name a pinned BASE binary "
            "state oracle under core/data/"
        )
        return
    path = Path(root) / reference
    if not path.is_file():
        errors.append(f"state.bytesReference {reference!r} does not exist")
        return
    try:
        frame = path.read_bytes()
    except OSError as error:
        errors.append(f"state.bytesReference {reference!r} is unreadable: {error}")
        return
    body, decode_error = _decode_state_frame(frame)
    if decode_error:
        errors.append(f"state.bytesReference {reference!r} {decode_error}")
        return
    if (
        isinstance(length, int)
        and not isinstance(length, bool)
        and length != len(body)
    ):
        errors.append(
            f"state.lengthBytes {length} does not match the decoded body length "
            f"{len(body)} of state.bytesReference {reference!r} "
            f"({len(frame)}-byte full 01 01 frame)"
        )


def _validate_state(errors: list[str], state, root: Path, model_code) -> None:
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
        reference = state.get("bytesReference")
        _require_string(errors, reference, "state.bytesReference")
        if isinstance(reference, str) and reference.strip():
            _validate_bytes_reference(errors, reference, length, root)
    expected_reference = STATE_BINARY_ORACLES.get(model_code)
    if (
        expected_reference is not None
        and state.get("bytesReference") != expected_reference
    ):
        errors.append(
            f"state.bytesReference for {model_code} must name "
            f"{expected_reference!r}, the committed binary state oracle"
        )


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
        revision = legacy.get("revision")
        symbol = legacy.get("symbol")
        if not isinstance(path_text, str) or not path_text.startswith("lib/src/devices/"):
            errors.append(
                "provenance.legacySource.path must name a legacy lib/src/devices source"
            )
        else:
            path = Path(root) / path_text
            if path.is_file():
                if not isinstance(symbol, str) or not symbol.strip():
                    errors.append("provenance.legacySource.symbol is required")
                elif symbol not in path.read_text(encoding="utf-8", errors="replace"):
                    errors.append(
                        f"provenance.legacySource.symbol {symbol!r} is not in {path_text}"
                    )
            else:
                error = resolve_historical_source(
                    root,
                    path_text,
                    symbol if isinstance(symbol, str) and symbol.strip() else None,
                    revision if isinstance(revision, str) and revision.strip() else None,
                )
                if error:
                    errors.append(f"provenance.legacySource: {error}")
        _require_string(errors, symbol, "provenance.legacySource.symbol")
        _require_string(errors, revision, "provenance.legacySource.revision")
        if (
            isinstance(revision, str)
            and revision.strip()
            and not PROVENANCE_COMPLETE_SHA.match(revision)
        ):
            errors.append(
                "provenance.legacySource.revision must be a full 40-character lowercase commit SHA"
            )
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


def _validate_expected(
    errors: list[str],
    expected,
    root: Path,
    gate,
    model_code: str | None = None,
    capability: str | None = None,
    group: str | None = None,
) -> None:
    ack_only = model_code == ACK_ONLY_MODEL and capability == ACK_ONLY_CAPABILITY
    if not isinstance(expected, dict):
        errors.append("expected must be an object")
        return
    allowed = {"availability", "read", "write", "basis"}
    unexpected = sorted(set(expected) - allowed)
    if unexpected:
        errors.append(f"expected has unexpected field(s) {unexpected}")

    availability_state = None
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
        else:
            availability_state = state
        reason = availability.get("reason")
        if state != "Available" and not (
            isinstance(reason, str) and reason.strip()
        ):
            errors.append(
                "expected.availability.reason is required when availability is not Available"
            )
        if "reason" in availability and not isinstance(reason, str):
            errors.append("expected.availability.reason must be a string")

    read_state = None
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
        else:
            read_state = state
        if state == "present" and "value" not in read:
            errors.append("expected.read.value is required when read.state is present")
        if state in ("absent", "unknown", "not_applicable") and "value" in read:
            errors.append(
                f"expected.read.value must not be present when read.state is {state}"
            )
        if state == "unknown" and not ack_only:
            errors.append(
                "expected.read.state 'unknown' is only allowed for ACK-only "
                "A3955/immersiveExperience; other capabilities confirm a value or absence"
            )
        if "detail" in read:
            _require_string(errors, read.get("detail"), "expected.read.detail")

    write_state = None
    write_outcome = None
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
        else:
            write_state = state
        outcome = write.get("outcome")
        if outcome not in WRITE_OUTCOMES:
            errors.append(
                f"expected.write.outcome must be one of {list(WRITE_OUTCOMES)}"
            )
        else:
            write_outcome = outcome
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
            if not body:
                errors.append(
                    "expected.write.outboundBody is required for an available write"
                )
            if command is None:
                errors.append("expected.write.command is required for an available write")
            if ack_only:
                if outcome not in ("Accepted", "Unconfirmed"):
                    errors.append(
                        "ACK-only A3955/immersiveExperience writes must use Accepted or "
                        "Unconfirmed; Applied/AlreadyInState cannot be claimed"
                    )
                if "stateAfter" in write:
                    errors.append(
                        "ACK-only A3955/immersiveExperience write must not claim a stateAfter value"
                    )
            else:
                if outcome in ("Accepted", "Unconfirmed"):
                    errors.append(
                        "ACK-only Accepted/Unconfirmed outcomes are restricted to "
                        "A3955/immersiveExperience; other writes require Applied or "
                        "AlreadyInState with stateAfter, or an explicit refusal before a frame"
                    )
                elif outcome not in ("Applied", "AlreadyInState"):
                    errors.append(
                        "an available non-ACK write must confirm with Applied or AlreadyInState"
                    )
                if not write.get("stateAfter"):
                    errors.append(
                        "expected.write.stateAfter is required when the write is confirmed"
                    )
                if read_state in ("absent", "unknown") or (
                    read_state == "not_applicable" and group != "actions"
                ):
                    errors.append(
                        "a confirmed read-back write requires expected.read.state 'present'"
                    )
        if "stateAfter" in write:
            state_after = write.get("stateAfter")
            if (
                not isinstance(state_after, (dict, str))
                or (isinstance(state_after, dict) and not state_after)
                or (isinstance(state_after, str) and not state_after.strip())
            ):
                errors.append(
                    "expected.write.stateAfter must be a non-empty object or string"
                )
            if outcome not in ("Applied", "AlreadyInState"):
                errors.append(
                    "expected.write.stateAfter is only valid for Applied/AlreadyInState read-back outcomes"
                )
        if "detail" in write:
            _require_string(errors, write.get("detail"), "expected.write.detail")

    ack_only_available = ack_only and (
        availability_state == "Available" or write_state == "available"
    )
    ack_only_negative = ack_only and availability_state in (
        "Unavailable",
        "ReadOnly",
        "Absent",
    )
    if ack_only_available and read_state is not None and read_state != "unknown":
        errors.append(
            "an Available A3955/immersiveExperience fixture must read state 'unknown' "
            "(ACK-only semantics)"
        )
    if ack_only_negative and read_state is not None and read_state not in (
        "absent",
        "not_applicable",
    ):
        errors.append(
            "negative availability for A3955/immersiveExperience requires read.state "
            "'absent' or 'not_applicable' without inventing a value"
        )

    if availability_state is not None and read_state is not None and write_state is not None:
        if availability_state == "Unavailable":
            if read_state not in ("absent", "not_applicable"):
                errors.append(
                    "availability Unavailable requires read.state absent or not_applicable"
                )
            if write_state == "available":
                errors.append(
                    "availability Unavailable cannot have write.state available"
                )
            if write_outcome not in ("Unavailable", "RejectedBeforeFrame", "NotApplicable"):
                errors.append(
                    "availability Unavailable requires a refused/not_applicable write outcome"
                )
        elif availability_state == "Absent":
            if read_state not in ("absent", "not_applicable"):
                errors.append(
                    "availability Absent requires read.state absent or not_applicable"
                )
            if write_state not in ("not_applicable", "refused"):
                errors.append(
                    "availability Absent requires write.state not_applicable or refused"
                )
        elif availability_state == "ReadOnly":
            if ack_only:
                if read_state not in ("absent", "not_applicable"):
                    errors.append(
                        "ReadOnly A3955/immersiveExperience requires read.state "
                        "absent or not_applicable (its value is not readable)"
                    )
            elif read_state != "present":
                errors.append("availability ReadOnly requires read.state present")
            if write_state == "available":
                errors.append(
                    "availability ReadOnly cannot have write.state available "
                    "(use not_applicable or an explicit refusal before a frame)"
                )
        elif availability_state == "Available":
            if group == "information":
                if write_state != "not_applicable":
                    errors.append(
                        "an Available information capability must have write.state not_applicable"
                    )
                if read_state != "present":
                    errors.append(
                        "an Available information capability requires read.state present"
                    )
            elif group == "actions":
                if read_state != "not_applicable":
                    errors.append(
                        "an Available action capability has no readable value; read.state must be not_applicable"
                    )
                if write_state == "not_applicable":
                    errors.append(
                        "an Available action capability cannot have write.state not_applicable"
                    )
            else:
                if not ack_only and read_state != "present":
                    errors.append(
                        "an Available control requires read.state present "
                        "(only A3955/immersiveExperience may declare unknown)"
                    )
                if write_state == "not_applicable":
                    errors.append(
                        "an Available control with no write must use ReadOnly or a refused write"
                    )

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
    registry_model = registry.get(model_code) if isinstance(model_code, str) else None
    if registry_model is None:
        errors.append(f"fixture model {model_code!r} is not in docs/model-parity-1.2.json")
    capability = record.get("capability")
    capability_group = None
    if not isinstance(capability, str) or not capability.strip():
        errors.append("fixture capability is required")
    elif registry_model is not None:
        if capability not in _model_capabilities(registry_model):
            errors.append(
                f"fixture capability {capability!r} is not in {model_code}'s demoSettings"
            )
        else:
            for group_name, ids in registry_model.get("demoSettings", {}).items():
                if capability in ids:
                    capability_group = group_name
                    break
    if isinstance(capability, str) and capability in PRIVACY_EXCLUDED_CAPABILITIES:
        errors.append(
            f"fixture capability {capability!r} is a privacy exception capability "
            "and cannot be a virtual-acceptance target"
        )
    gate = _android(root)
    _validate_state(
        errors,
        record.get("state"),
        root,
        model_code if isinstance(model_code, str) else None,
    )
    _validate_provenance(errors, record.get("provenance"), root, gate)
    _validate_expected(
        errors,
        record.get("expected"),
        root,
        gate,
        model_code if isinstance(model_code, str) else None,
        capability if isinstance(capability, str) else None,
        capability_group,
    )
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
    if not isinstance(registry, dict):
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
    """Validate one ticket's structured matrix/fixture handoff to #471.

    Only model tickets #466–#470 are accepted. A target must currently be
    `gap` and a handoff may move each row/capabilityGap exactly once; duplicate
    models, rows, capability gaps or re-application of an already closed target
    are rejected.
    """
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
    elif ticket not in HANDOFF_TICKETS:
        errors.append(
            f"handoff ticket {ticket} is not one of the model handoff tickets "
            f"{list(HANDOFF_TICKETS)}"
        )
    contract_sha = payload.get("contractSha")
    if not isinstance(contract_sha, str) or not _ANDROID_MODULE.COMMIT_SHA.match(contract_sha):
        errors.append("handoff contractSha must be a 40-char lowercase commit SHA")
    models_by_code = {model["code"]: model for model in data.get("models", [])}
    models_payload = payload.get("models")
    if not isinstance(models_payload, list) or not models_payload:
        errors.append("handoff models must be a non-empty list")
        models_payload = []
    seen_models: set[str] = set()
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
        if not isinstance(code, str) or not code.strip():
            errors.append(f"{label}: code must be a non-empty string")
            continue
        label = f"{label} ({code})"
        if code in seen_models:
            errors.append(f"{label}: duplicate model code in handoff")
            continue
        seen_models.add(code)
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
        gaps_payload = model_payload.get("capabilityGaps", [])
        if not isinstance(gaps_payload, list):
            errors.append(f"{label}: capabilityGaps must be a list")
            gaps_payload = []
        if not rows_payload and not gaps_payload:
            errors.append(f"{label}: handoff names no row or capabilityGap change")
        seen_rows: set[tuple[str, str]] = set()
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
            operation = row_payload.get("operation")
            call_site = row_payload.get("callSite")
            if not isinstance(operation, str) or not operation.strip() or not isinstance(
                call_site, str
            ) or not call_site.strip():
                errors.append(f"{row_label}: operation and callSite must be non-empty strings")
                continue
            key = (operation, call_site)
            if key in seen_rows:
                errors.append(f"{label}/{operation}/{call_site}: duplicate row in handoff")
                continue
            seen_rows.add(key)
            current = current_rows.get(key)
            if current is None:
                errors.append(
                    f"{row_label}: no matrix row for operation/callSite {key!r}"
                )
                continue
            row_label = f"{code}/{operation}/{call_site}"
            if row_payload.get("status") != "verified":
                errors.append(f"{row_label}: handoff may only close a row to verified")
            if current.get("status") != "gap":
                errors.append(
                    f"{row_label}: target row is already {current.get('status')!r}; "
                    "handoff may only move gap -> verified (re-application rejected)"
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
        seen_gaps: set[str] = set()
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
            if not isinstance(capability, str) or not capability.strip():
                errors.append(f"{gap_label}: capability must be a non-empty string")
                continue
            if capability in seen_gaps:
                errors.append(
                    f"{label}/{capability}: duplicate capabilityGap in handoff"
                )
                continue
            seen_gaps.add(capability)
            current = current_gaps.get(capability)
            if current is None:
                errors.append(
                    f"{gap_label}: {capability!r} is not in {code}'s capabilityGaps"
                )
                continue
            gap_label = f"{code}/{capability} capabilityGap"
            if gap_payload.get("status") != "resolved":
                errors.append(f"{gap_label}: handoff may only resolve a capabilityGap")
            if current.get("status") != "gap":
                errors.append(
                    f"{gap_label}: target capabilityGap is already "
                    f"{current.get('status')!r}; handoff may only move gap -> resolved "
                    "(re-application rejected)"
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


# -- historical parity provenance (#487) -----------------------------------

PROVENANCE_RELATIVE = "docs/model-parity-provenance.json"
PROVENANCE_SCHEMA_VERSION = 1
HISTORICAL_SOURCE_PREFIX = "lib/src/devices/"
ANDROID_SOURCE_PREFIX = "android/app/src/main/java/com/oppzippy/openscq30/"
ANDROID_HISTORICAL_RUST_PATHS = frozenset({
    "lib/src/api/device.rs",
    "lib/src/api/quick_presets.rs",
    "lib/src/api/session.rs",
})
ANDROID_BASELINE_CITATION = re.compile(
    r"\.callSites\[\d+\]\.ref|\.(?:models\[\d+\]\.rows|application)\[\d+\]\.legacy\[\d+\]"
)
PROVENANCE_TEST_PREFIXES = ("core/", "lib/", "android/", "cli/", "transports/")
PROVENANCE_TEXT_SUFFIXES = (".json", ".md", ".txt")
PROVENANCE_COMPLETE_SHA = re.compile(r"^[0-9a-f]{40}$")
PROVENANCE_SHA256 = re.compile(r"^[0-9a-f]{64}$")
PROVENANCE_SOURCE_TYPES = {
    "legacy_source": "A reference to a preserved legacy protocol source path and symbol at a recorded commit; the ledger stores no executable legacy code.",
    "sanitized_capture": "A recorded example or captured state whose identifiers were replaced with synthetic values and whose checksum was recomputed.",
    "reconstruction": "An expectation reconstructed from a recorded reference state by documented field edits or variant synthesis.",
    "synthetic_reply": "A protocol reply generated from the documented layout with synthetic placeholders; it is not a measured capture.",
    "legacy_reference": "An unchanged checked-in legacy reference or device-faker fixture.",
}
PROVENANCE_EVIDENCE_TYPES = (
    "sanitized_capture",
    "reconstruction",
    "synthetic_reply",
    "legacy_reference",
)
PROVENANCE_SOURCE_FIELDS = {
    "revision",
    "path",
    "symbol",
    "symbols",
    "sourceType",
    "transformations",
    "oracle",
    "authorship",
    "masking",
    "symbolEvidence",
}
PROVENANCE_EVIDENCE_FIELDS = {
    "id",
    "revision",
    "path",
    "symbol",
    "sourceType",
    "transformations",
    "origin",
    "oracle",
    "authorship",
    "masking",
}
_PROVENANCE_BUNDLE_CACHE: dict[tuple, tuple] = {}
_PROVENANCE_GATE_CACHE: dict[str, object] = {}


def _provenance_gate(root: Path):
    key = str(Path(root).resolve())
    gate = _PROVENANCE_GATE_CACHE.get(key)
    if gate is None:
        gate = _android(Path(root))
        _PROVENANCE_GATE_CACHE[key] = gate
    return gate


def _safe_repository_path(path_text, prefix: str | None = None) -> bool:
    if not isinstance(path_text, str) or not path_text or path_text != path_text.strip():
        return False
    if "\\" in path_text or path_text.startswith("/") or ":" in path_text:
        return False
    parts = path_text.split("/")
    if any(part in ("", ".", "..") for part in parts):
        return False
    if prefix is not None and not path_text.startswith(prefix):
        return False
    return True


def historical_android_source_reference(reference: str) -> tuple[str, str] | None:
    """Identify archived source citations in the legacy rows and call-site inventory."""
    if not reference.startswith("source:"):
        return None
    path, _, anchor = reference.removeprefix("source:").partition("::")
    if path.startswith("android/app/src/main/") or path in ANDROID_HISTORICAL_RUST_PATHS:
        return path, anchor
    return None


def android_excerpt_sha256(revision: str, path: str, anchor: str, excerpt: str) -> str:
    """Bind the minimal excerpt to its exact historical location."""
    return hashlib.sha256("\0".join((revision, path, anchor, excerpt)).encode("utf-8")).hexdigest()


@lru_cache(maxsize=32)
def _git_has_revision(root: Path, revision: str) -> bool:
    if not (root / ".git").exists():
        return False
    try:
        result = _read_git_object(root, revision + "^{commit}", "cat-file", "-t")
    except FileNotFoundError:
        return False
    return result.returncode == 0


def _read_git_object(root: Path, spec: str, *command: str):
    return subprocess.run(
        ["git", "--no-replace-objects", "-C", str(root), *command, spec],
        env={**os.environ, "GIT_NO_LAZY_FETCH": "1"},
        encoding="utf-8",
        capture_output=True,
        check=False,
    )


@lru_cache(maxsize=128)
def _git_source_lines(root: Path, revision: str, path: str) -> frozenset[str]:
    result = _read_git_object(root, f"{revision}:{path}", "cat-file", "blob")
    if result.returncode != 0:
        return frozenset()
    return frozenset(line.strip() for line in result.stdout.splitlines())


def validate_historical_android_sources(
    archive, root: Path, source_revision: str
) -> tuple[set[tuple[str, str]], list[str]]:
    """Return exact legacy citations backed by the local archive.

    When the original commit is present, also verify each archived line against
    its blob. Shallow checkouts and source archives consume the same committed
    excerpts and revision-bound digests, without consulting the network.
    """
    if not isinstance(archive, dict) or set(archive) != {"revision", "files"}:
        return set(), ["androidSources must contain revision and files"]
    revision = archive["revision"]
    if (
        not isinstance(revision, str)
        or not PROVENANCE_COMPLETE_SHA.fullmatch(revision)
        or revision != source_revision
    ):
        return set(), ["androidSources revision must equal the full Android sourceRevision"]
    files = archive["files"]
    if not isinstance(files, dict) or not files:
        return set(), ["androidSources.files must be a non-empty object"]
    checked = set()
    errors = []
    verify_git = _git_has_revision(root, revision)
    for path, anchors in files.items():
        rust_source = path in ANDROID_HISTORICAL_RUST_PATHS
        if not rust_source and (
            not _safe_repository_path(path, ANDROID_SOURCE_PREFIX) or not path.endswith(".kt")
        ):
            errors.append(f"androidSources has an invalid historical source path {path!r}")
            continue
        if not isinstance(anchors, dict) or not anchors:
            errors.append(f"androidSources {path} needs at least one anchor")
            continue
        lines = _git_source_lines(root, revision, path) if verify_git else None
        for anchor, entry in anchors.items():
            label = f"androidSources {path}::{anchor}"
            if not isinstance(entry, dict) or set(entry) != {"excerpt", "sha256"}:
                errors.append(f"{label} must contain excerpt and sha256")
                continue
            excerpt = entry["excerpt"]
            if (
                len(anchor) < 6
                or anchor != anchor.strip()
                or not isinstance(excerpt, str)
                or excerpt != excerpt.strip()
                or not 1 <= len(excerpt) <= 400
                or any(char in excerpt for char in "\0\r\n")
                or anchor not in excerpt
            ):
                errors.append(f"{label} needs an exact anchor on a single historical source line")
                continue
            if rust_source:
                declaration, separator, _ = excerpt.partition("(")
                function = re.fullmatch(r"(?:pub )?(?:async )?fn ([A-Za-z_][A-Za-z0-9_]*)", declaration)
                if not separator or function is None or anchor not in (declaration, function[1]):
                    errors.append(f"{label} must name the exact historical Rust function")
                    continue
            if entry["sha256"] != android_excerpt_sha256(revision, path, anchor, excerpt):
                errors.append(f"{label} historical source digest mismatch")
                continue
            if lines is not None and excerpt not in lines:
                errors.append(f"{label} excerpt is not in the file at {revision}")
                continue
            before = len(errors)
            _check_no_private_literals(errors, {"excerpt": excerpt})
            if len(errors) == before:
                checked.add((path, anchor))
    return checked, errors


def oracle_sha256(root: Path, relative: str) -> str:
    """Hash a fixture oracle in canonical LF form, independent of checkout EOL."""
    data = (Path(root) / relative).read_bytes()
    if Path(relative).suffix.lower() in PROVENANCE_TEXT_SUFFIXES:
        data = data.replace(b"\r\n", b"\n")
    return hashlib.sha256(data).hexdigest()


def _sha256_file_cached(root: Path, relative: str) -> str:
    path = Path(root) / relative
    stat = path.stat()
    key = (str(path.resolve()), stat.st_mtime_ns, stat.st_size)
    cached = _PROVENANCE_BUNDLE_CACHE.get(("sha", key))
    if cached is not None:
        return cached
    digest = oracle_sha256(root, relative)
    _PROVENANCE_BUNDLE_CACHE[("sha", key)] = digest
    return digest


def _historical_ref_from_value(value: str):
    """Extract one legacy source reference from a document string."""
    if not isinstance(value, str):
        return None
    text = value
    for kind in ("source", "test", "doc", "fixture", "matrix", "run"):
        prefix = kind + ":"
        if text.startswith(prefix):
            if kind not in ("source",):
                return None
            text = text[len(prefix):]
            break
    path_part, separator, anchor = text.partition("::")
    path_part = path_part.split("#", 1)[0]
    if not _safe_repository_path(path_part, HISTORICAL_SOURCE_PREFIX):
        return None
    if not re.fullmatch(r"[A-Za-z0-9_./-]+", path_part):
        return None
    return path_part, (anchor if separator and anchor else None)


def _walk_strings(value, location: str = ""):
    if isinstance(value, dict):
        for key, item in value.items():
            yield from _walk_strings(item, f"{location}.{key}")
    elif isinstance(value, list):
        for index, item in enumerate(value):
            yield from _walk_strings(item, f"{location}[{index}]")
    elif isinstance(value, str):
        yield location, value


def _read_json_doc(root: Path, relative: str):
    try:
        return json.loads((Path(root) / relative).read_text(encoding="utf-8")), None
    except OSError as error:
        return None, f"cannot read {relative}: {error}"
    except json.JSONDecodeError as error:
        return None, f"{relative} is not valid JSON: {error}"


def _historical_reference_catalog(root: Path):
    """Return each distinct legacy-source reference consumed by parity documents."""
    root = Path(root)
    references: list[dict] = []
    errors: list[str] = []

    matrix, error = _read_json_doc(root, "docs/model-parity-1.2.json")
    if error:
        errors.append(error)
    else:
        legacy_revision = matrix.get("legacyRevision")
        for _location, value in _walk_strings(matrix):
            parsed = _historical_ref_from_value(value)
            if parsed:
                references.append(
                    {
                        "consumer": "matrix",
                        "path": parsed[0],
                        "symbol": parsed[1],
                        "revision": legacy_revision,
                    }
                )
    android_doc, error = _read_json_doc(root, "docs/model-parity-android.json")
    if error:
        errors.append(error)
    else:
        source_revision = android_doc.get("sourceRevision")
        for _location, value in _walk_strings(android_doc):
            parsed = _historical_ref_from_value(value)
            if parsed:
                references.append(
                    {
                        "consumer": "android",
                        "path": parsed[0],
                        "symbol": parsed[1],
                        "revision": source_revision,
                    }
                )
            elif isinstance(value, str) and _safe_repository_path(
                value, HISTORICAL_SOURCE_PREFIX
            ):
                references.append(
                    {
                        "consumer": "android",
                        "path": value,
                        "symbol": None,
                        "revision": source_revision,
                    }
                )

    fixtures_doc, error = _read_json_doc(
        root, "docs/model-parity-android-fixtures.json"
    )
    if error:
        errors.append(error)
    else:
        for record in fixtures_doc.get("fixtures", []):
            if not isinstance(record, dict):
                continue
            provenance = record.get("provenance", {})
            if not isinstance(provenance, dict):
                continue
            legacy = provenance.get("legacySource", {})
            if isinstance(legacy, dict):
                path_text = legacy.get("path")
                if isinstance(path_text, str) and _safe_repository_path(
                    path_text, HISTORICAL_SOURCE_PREFIX
                ):
                    references.append(
                        {
                            "consumer": "fixtures",
                            "path": path_text,
                            "symbol": legacy.get("symbol")
                            if isinstance(legacy.get("symbol"), str)
                            else None,
                            "revision": legacy.get("revision")
                            if isinstance(legacy.get("revision"), str)
                            else None,
                        }
                    )
            expected = record.get("expected", {})
            basis_lists = [provenance.get("basis", [])]
            if isinstance(expected, dict):
                basis_lists.append(expected.get("basis", []))
            for basis in basis_lists:
                if not isinstance(basis, list):
                    continue
                for reference_text in basis:
                    if isinstance(reference_text, str) and reference_text.startswith(
                        "source:"
                    ):
                        parsed = _historical_ref_from_value(reference_text)
                        if parsed:
                            references.append(
                                {
                                    "consumer": "fixtures",
                                    "path": parsed[0],
                                    "symbol": parsed[1],
                                    "revision": None,
                                }
                            )

    surfaces_doc, error = _read_json_doc(root, "docs/model-parity-surfaces.json")
    if error:
        errors.append(error)
    else:
        for _location, value in _walk_strings(surfaces_doc):
            parsed = _historical_ref_from_value(value)
            if parsed:
                references.append(
                    {
                        "consumer": "surfaces",
                        "path": parsed[0],
                        "symbol": parsed[1],
                        "revision": None,
                    }
                )
    deduplicated: list[dict] = []
    seen: set[tuple] = set()
    for reference in references:
        key = (
            reference["consumer"],
            reference["path"],
            reference["symbol"],
            reference["revision"],
        )
        if key in seen:
            continue
        seen.add(key)
        deduplicated.append(reference)
    return deduplicated, errors


def historical_reference_inventory(root: Path = ROOT) -> tuple[dict, list[str]]:
    """Summarise historical source consumers for inventory tests and reports."""
    references, errors = _historical_reference_catalog(Path(root))
    by_consumer: dict[str, set[str]] = {}
    for reference in references:
        by_consumer.setdefault(reference["consumer"], set()).add(reference["path"])
    union = set().union(*by_consumer.values()) if by_consumer else set()
    summary = {
        "referenceCount": len(references),
        "byConsumer": {
            consumer: sorted(paths) for consumer, paths in sorted(by_consumer.items())
        },
        "union": sorted(union),
    }
    return summary, errors


def _validate_oracles(
    errors: list[str],
    root: Path,
    gate,
    oracles,
    label: str,
    require_test: bool = True,
    require_reference: bool = True,
) -> None:
    if not isinstance(oracles, list) or not oracles:
        errors.append(f"{label}: oracle must be a non-empty list")
        return
    kinds = []
    for index, oracle in enumerate(oracles):
        item_label = f"{label}.oracle[{index}]"
        if not isinstance(oracle, dict):
            errors.append(f"{item_label} must be an object")
            continue
        kind = oracle.get("kind")
        kinds.append(kind)
        if kind == "test":
            allowed = {"kind", "path", "symbol"}
            if set(oracle) - allowed:
                errors.append(f"{item_label} has unexpected field(s) {sorted(set(oracle) - allowed)}")
            path_text = oracle.get("path")
            symbol = oracle.get("symbol")
            if not _safe_repository_path(path_text) or not isinstance(path_text, str) or not path_text.startswith(PROVENANCE_TEST_PREFIXES):
                errors.append(f"{item_label}: test oracle path must name a repository test source")
                continue
            if not isinstance(symbol, str) or not symbol.strip() or any(ch in symbol for ch in "\r\n"):
                errors.append(f"{item_label}: test oracle symbol must be a non-empty test name")
                continue
            error = gate._resolve_test(path_text, symbol)
            if error:
                errors.append(f"{item_label}: {error}")
        elif kind == "fixture":
            allowed = {"kind", "path", "sha256", "anchor"}
            if set(oracle) - allowed:
                errors.append(f"{item_label} has unexpected field(s) {sorted(set(oracle) - allowed)}")
            path_text = oracle.get("path")
            digest = oracle.get("sha256")
            if not _safe_repository_path(path_text) or path_text not in ORACLE_FIXTURE_PATHS:
                errors.append(
                    f"{item_label}: fixture oracle path must name a pinned independent fixture "
                    "under core/data/ or the legacy-demo snapshot"
                )
                continue
            path = Path(root) / path_text
            if not path.is_file():
                errors.append(f"{item_label}: fixture oracle {path_text!r} does not exist")
                continue
            if not isinstance(digest, str) or not PROVENANCE_SHA256.match(digest):
                errors.append(f"{item_label}: fixture oracle sha256 must be a 64-character lowercase hash")
                continue
            try:
                actual = _sha256_file_cached(root, path_text)
            except OSError as error:
                errors.append(f"{item_label}: fixture oracle {path_text!r} is unreadable: {error}")
                continue
            if actual != digest:
                errors.append(
                    f"{item_label}: fixture oracle {path_text!r} sha256 mismatch (recorded {digest}, actual {actual})"
                )
            anchor = oracle.get("anchor")
            if anchor is not None:
                if not isinstance(anchor, str) or not anchor:
                    errors.append(f"{item_label}: fixture oracle anchor must be a non-empty string")
                else:
                    anchor_error = _exact_oracle_anchor_error(
                        root, "fixture", path_text, anchor, item_label
                    )
                    if anchor_error:
                        errors.append(anchor_error)
        elif kind == "doc":
            allowed = {"kind", "path", "anchor"}
            if set(oracle) - allowed:
                errors.append(f"{item_label} has unexpected field(s) {sorted(set(oracle) - allowed)}")
            path_text = oracle.get("path")
            anchor = oracle.get("anchor")
            if path_text not in ORACLE_DOC_PATHS:
                errors.append(
                    f"{item_label}: doc oracle {path_text!r} must be one of {list(ORACLE_DOC_PATHS)}"
                )
                continue
            if not isinstance(anchor, str) or not anchor:
                errors.append(f"{item_label}: doc oracle needs a non-empty exact anchor")
                continue
            anchor_error = _exact_oracle_anchor_error(
                root, "doc", path_text, anchor, item_label
            )
            if anchor_error:
                errors.append(anchor_error)
        else:
            errors.append(f"{item_label}: oracle kind must be test, fixture or doc")
    if require_test and "test" not in kinds:
        errors.append(f"{label}: oracle needs a live test reference")
    if require_reference and not any(kind in ("fixture", "doc") for kind in kinds):
        errors.append(f"{label}: oracle needs an independent fixture or doc reference")


def _validate_symbol_evidence(errors: list[str], root: Path, entry: dict, label: str) -> None:
    symbols = entry.get("symbols")
    if (
        not isinstance(symbols, list)
        or not symbols
        or not all(isinstance(symbol, str) and symbol.strip() for symbol in symbols)
        or len(set(symbols)) != len(symbols)
    ):
        errors.append(f"{label}: symbols must be a non-empty list of unique non-empty strings")
        return
    symbol_primary = entry.get("symbol")
    if not isinstance(symbol_primary, str) or symbol_primary not in symbols:
        errors.append(f"{label}: symbol must name one of the recorded symbols")
    evidence = entry.get("symbolEvidence")
    if not isinstance(evidence, list) or not evidence:
        errors.append(f"{label}: symbolEvidence must be a non-empty list")
        return
    seen: dict[str, str] = {}
    for index, item in enumerate(evidence):
        item_label = f"{label}.symbolEvidence[{index}]"
        if not isinstance(item, dict) or set(item) != {"symbol", "excerpt", "sha256"}:
            errors.append(f"{item_label} must contain symbol, excerpt and sha256")
            continue
        symbol = item.get("symbol")
        excerpt = item.get("excerpt")
        digest = item.get("sha256")
        if not isinstance(symbol, str) or not symbol:
            errors.append(f"{item_label}: symbol is required")
            continue
        if symbol in seen:
            errors.append(f"{item_label}: duplicate symbol {symbol!r}")
            continue
        seen[symbol] = digest if isinstance(digest, str) else ""
        if not isinstance(excerpt, str) or not excerpt or "\n" in excerpt or "\r" in excerpt:
            errors.append(f"{item_label}: excerpt must be a single non-empty line")
            continue
        if len(excerpt) > 400:
            errors.append(f"{item_label}: excerpt is longer than the minimal evidence limit")
        if symbol not in excerpt:
            errors.append(f"{item_label}: excerpt does not contain symbol {symbol!r}")
        if not isinstance(digest, str) or not PROVENANCE_SHA256.match(digest):
            errors.append(f"{item_label}: sha256 must be a 64-character lowercase hash")
        elif hashlib.sha256(excerpt.encode("utf-8")).hexdigest() != digest:
            errors.append(f"{item_label}: excerpt sha256 mismatch")
        _check_no_private_literals(errors, {"excerpt": excerpt})
    if set(seen) != set(symbols):
        errors.append(f"{label}: symbolEvidence must cover every recorded symbol exactly once")


def _validate_provenance_source_entry(errors: list[str], entry, root: Path, gate, label: str) -> None:
    if not isinstance(entry, dict):
        errors.append(f"{label} must be an object")
        return
    unexpected = sorted(set(entry) - PROVENANCE_SOURCE_FIELDS)
    if unexpected:
        errors.append(f"{label} has unexpected field(s) {unexpected}")
    missing = sorted(PROVENANCE_SOURCE_FIELDS - set(entry))
    if missing:
        errors.append(f"{label} is missing field(s) {missing}")
    revision = entry.get("revision")
    if not isinstance(revision, str) or not PROVENANCE_COMPLETE_SHA.match(revision):
        errors.append(f"{label}: revision must be a full 40-character lowercase commit SHA")
    path_text = entry.get("path")
    if not _safe_repository_path(path_text, HISTORICAL_SOURCE_PREFIX):
        errors.append(f"{label}: path must be repository-relative under {HISTORICAL_SOURCE_PREFIX}")
    if entry.get("sourceType") != "legacy_source":
        errors.append(f"{label}: sourceType must be legacy_source")
    transformations = entry.get("transformations")
    if (
        not isinstance(transformations, list)
        or not transformations
        or not all(isinstance(item, str) and item.strip() for item in transformations)
    ):
        errors.append(f"{label}: transformations must be a non-empty list of strings")
    for field in ("authorship", "masking"):
        _require_string(errors, entry.get(field), f"{label}.{field}")
    _validate_symbol_evidence(errors, root, entry, label)
    _validate_oracles(errors, root, gate, entry.get("oracle"), label)
    _check_no_private_literals(errors, entry)


def _validate_provenance_evidence_entry(errors: list[str], entry, root: Path, gate, label: str) -> None:
    if not isinstance(entry, dict):
        errors.append(f"{label} must be an object")
        return
    unexpected = sorted(set(entry) - PROVENANCE_EVIDENCE_FIELDS)
    if unexpected:
        errors.append(f"{label} has unexpected field(s) {unexpected}")
    missing = sorted(PROVENANCE_EVIDENCE_FIELDS - set(entry))
    if missing:
        errors.append(f"{label} is missing field(s) {missing}")
    _require_string(errors, entry.get("id"), f"{label}.id")
    revision = entry.get("revision")
    if not isinstance(revision, str) or not PROVENANCE_COMPLETE_SHA.match(revision):
        errors.append(f"{label}: revision must be a full 40-character lowercase commit SHA")
    path_text = entry.get("path")
    if not _safe_repository_path(path_text, HISTORICAL_SOURCE_PREFIX):
        errors.append(f"{label}: path must be repository-relative under {HISTORICAL_SOURCE_PREFIX}")
    _require_string(errors, entry.get("symbol"), f"{label}.symbol")
    source_type = entry.get("sourceType")
    if source_type not in PROVENANCE_EVIDENCE_TYPES:
        errors.append(f"{label}: sourceType must be one of {list(PROVENANCE_EVIDENCE_TYPES)}")
    transformations = entry.get("transformations")
    if (
        not isinstance(transformations, list)
        or not transformations
        or not all(isinstance(item, str) and item.strip() for item in transformations)
    ):
        errors.append(f"{label}: transformations must be a non-empty list of strings")
    for field in ("origin", "authorship", "masking"):
        _require_string(errors, entry.get(field), f"{label}.{field}")
    origin = entry.get("origin") if isinstance(entry.get("origin"), str) else ""
    masking = entry.get("masking") if isinstance(entry.get("masking"), str) else ""
    context = (origin + " " + masking).lower()
    if source_type == "reconstruction":
        if not any(token in context for token in ("reconstruct", "derived", "rebuilt", "modified", "edited", "set to", "body[")):
            errors.append(f"{label}: reconstruction origin must describe the reconstruction")
    elif source_type == "sanitized_capture":
        if not any(token in origin.lower() for token in ("issue", "captured", "masked")):
            errors.append(f"{label}: sanitized_capture origin must identify the masked capture or example")
    elif source_type == "synthetic_reply":
        if not re.search(r"synthetic[^.]{0,60}(placeholder|peer|reply)", context):
            errors.append(f"{label}: synthetic_reply origin must identify synthetic placeholders, not a capture")
    elif source_type == "legacy_reference":
        if not any(token in context for token in ("legacy", "reference", "copied", "device-faker", "faker")):
            errors.append(f"{label}: legacy_reference origin must identify the legacy reference")
    _validate_oracles(errors, root, gate, entry.get("oracle"), label)
    _check_no_private_literals(errors, entry)


def _validate_evidence_fixture_links(
    errors: list[str], root: Path, evidence: list, source_entries: list
) -> None:
    """Every fixture and pinned oracle in the ledger must stay linked."""
    fixtures_doc, error = _read_json_doc(root, FIXTURES_RELATIVE)
    if error:
        errors.append(error)
        fixtures = []
    else:
        fixtures = fixtures_doc.get("fixtures", []) if isinstance(fixtures_doc, dict) else []
        if not isinstance(fixtures, list):
            errors.append(f"{FIXTURES_RELATIVE} fixtures must be a list")
            fixtures = []
    evidence_by_id = {
        entry.get("id"): entry
        for entry in evidence
        if isinstance(entry, dict) and isinstance(entry.get("id"), str)
    }
    fixture_ids: set[str] = set()
    for record in fixtures:
        if not isinstance(record, dict) or not isinstance(record.get("id"), str):
            continue
        fixture_id = record["id"]
        fixture_ids.add(fixture_id)
        entry = evidence_by_id.get(fixture_id)
        if entry is None:
            errors.append(
                f"fixture {fixture_id!r} has no provenance evidence entry in "
                f"{PROVENANCE_RELATIVE}"
            )
            continue
        provenance = record.get("provenance")
        if not isinstance(provenance, dict):
            continue
        legacy = provenance.get("legacySource")
        if isinstance(legacy, dict):
            for field in ("path", "revision", "symbol"):
                value = legacy.get(field)
                if isinstance(value, str) and entry.get(field) != value:
                    errors.append(
                        f"evidence {fixture_id!r}.{field} must match fixture "
                        f"provenance.legacySource.{field}"
                    )
        kind = provenance.get("kind")
        source_type = entry.get("sourceType")
        if kind == "reconstruction" and source_type != "reconstruction":
            errors.append(
                f"evidence {fixture_id!r}: reconstruction fixture must use "
                "sourceType 'reconstruction'"
            )
        elif kind == "legacy_reference" and source_type not in (
            "legacy_reference",
            "sanitized_capture",
        ):
            errors.append(
                f"evidence {fixture_id!r}: legacy_reference fixture must remain "
                "legacy_reference or sanitized_capture"
            )
    # These synthetic page sets are pinned outside the fixture registry.
    # A citation by a different ledger entry cannot establish their provenance.
    peer_pages = {
        f"oracle:{path}": path
        for path in ORACLE_FIXTURE_PATHS
        if path.endswith("-peers-reference.json")
    }
    for evidence_id, path in peer_pages.items():
        if evidence_id not in evidence_by_id:
            errors.append(f"missing evidence {evidence_id!r}")
            continue
        _validate_peer_page_evidence(
            errors, root, path, evidence_by_id[evidence_id], source_entries
        )
    for evidence_id in evidence_by_id:
        if evidence_id not in fixture_ids and evidence_id not in peer_pages:
            errors.append(
                f"evidence entry {evidence_id!r} is not linked to a fixture record "
                "or a pinned oracle"
            )


def _validate_peer_page_evidence(
    errors: list[str], root: Path, path: str, entry: dict, sources: list[dict]
) -> None:
    label = f"evidence {entry['id']!r}"
    oracles = entry.get("oracle")
    if not isinstance(oracles, list) or not any(
        isinstance(item, dict) and item.get("kind") == "fixture" and item.get("path") == path
        for item in oracles
    ):
        errors.append(f"{label}.oracle must cite its own pinned fixture")
    doc, error = _read_json_doc(root, path)
    if error:
        errors.append(error)
        return
    pages = doc.get("peerPages") if isinstance(doc, dict) else None
    source = pages.get("formatSource") if isinstance(pages, dict) else None
    if not isinstance(source, str) or "::" not in source:
        errors.append(f"{label}: missing peerPages.formatSource in {path}")
        return
    source_path, symbol = source.rsplit("::", 1)
    revision = doc.get("legacyRevision")
    for field, expected in (
        ("path", source_path),
        ("revision", revision),
        ("symbol", symbol),
        ("sourceType", "synthetic_reply"),
    ):
        if entry.get(field) != expected:
            errors.append(f"{label}.{field} must match {path} ({expected})")
    if not any(
        item.get("path") == source_path
        and item.get("revision") == revision
        and isinstance(item.get("symbols"), list)
        and symbol in item["symbols"]
        for item in sources
    ):
        errors.append(f"{label}: no matching source entry for {source}")


# Pins the archived matrix identity and the two distinct column mappings, including offline exports.
DESKTOP_ORIGIN_SHA256 = "6cb88a3307a2b3f16ee89ff213726d24479022e50b97630230b30decfb3d5930"


def validate_desktop_origin(record) -> list[str]:
    fingerprint = hashlib.sha256(json.dumps(record, sort_keys=True).encode()).hexdigest()
    if fingerprint != DESKTOP_ORIGIN_SHA256:
        return ["desktopSurfaces: the historical matrix or its column mapping changed"]
    return []


def validate_provenance_data(data, root: Path = ROOT) -> list[str]:
    """Validate the committed provenance ledger using only local files."""
    root = Path(root)
    errors: list[str] = []
    if not isinstance(data, dict):
        return ["provenance ledger must be a JSON object"]
    allowed_top = {
        "schemaVersion", "legacyRevision", "description", "sourceTypes", "sources", "evidence",
        "androidSources", "desktopSurfaces",
    }
    errors.extend(validate_desktop_origin(data.get("desktopSurfaces")))
    unexpected = sorted(set(data) - allowed_top)
    if unexpected:
        errors.append(f"provenance ledger has unexpected field(s) {unexpected}")
    if data.get("schemaVersion") != PROVENANCE_SCHEMA_VERSION:
        errors.append(
            f"provenance ledger schemaVersion must be {PROVENANCE_SCHEMA_VERSION}"
        )
    legacy_revision = data.get("legacyRevision")
    if not isinstance(legacy_revision, str) or not PROVENANCE_COMPLETE_SHA.match(legacy_revision):
        errors.append("provenance ledger legacyRevision must be a full 40-character lowercase commit SHA")
    _require_string(errors, data.get("description"), "provenance ledger description")
    source_types = data.get("sourceTypes")
    if not isinstance(source_types, dict) or set(source_types) != set(PROVENANCE_SOURCE_TYPES):
        errors.append(
            "provenance ledger sourceTypes must define exactly "
            + ", ".join(sorted(PROVENANCE_SOURCE_TYPES))
        )
    else:
        for name, description in source_types.items():
            _require_string(errors, description, f"provenance ledger sourceTypes.{name}")

    sources = data.get("sources")
    evidence = data.get("evidence")
    if not isinstance(sources, list) or not sources:
        errors.append("provenance ledger sources must be a non-empty list")
        sources = []
    if not isinstance(evidence, list) or not evidence:
        errors.append("provenance ledger evidence must be a non-empty list")
        evidence = []

    gate = _provenance_gate(root)
    android_sources, android_errors = validate_historical_android_sources(
        data.get("androidSources"), root, gate.data.get("sourceRevision")
    )
    errors.extend(android_errors)
    expected_android_sources = {
        citation
        for location, value in _walk_strings(gate.data)
        if ANDROID_BASELINE_CITATION.fullmatch(location)
        and (citation := historical_android_source_reference(value)) is not None
    }
    for path, anchor in sorted(expected_android_sources - android_sources):
        errors.append(f"androidSources does not cover the historical reference {path}::{anchor}")
    for path, anchor in sorted(android_sources - expected_android_sources):
        errors.append(f"androidSources has an unreferenced entry {path}::{anchor}")
    seen_pairs: set[tuple] = set()
    source_entries: list[dict] = []
    for index, entry in enumerate(sources):
        label = f"sources[{index}]"
        if isinstance(entry, dict):
            path_text = entry.get("path")
            revision = entry.get("revision")
            if isinstance(path_text, str):
                label += f" ({path_text}@{str(revision)[:12]})"
            pair = (path_text, revision)
            if pair in seen_pairs:
                errors.append(f"{label}: duplicate source entry")
            seen_pairs.add(pair)
            source_entries.append(entry)
        _validate_provenance_source_entry(errors, entry, root, gate, label)

    seen_ids: set[str] = set()
    for index, entry in enumerate(evidence):
        label = f"evidence[{index}]"
        if isinstance(entry, dict) and isinstance(entry.get("id"), str):
            label += f" ({entry['id']})"
            if entry["id"] in seen_ids:
                errors.append(f"{label}: duplicate evidence id")
            seen_ids.add(entry["id"])
        _validate_provenance_evidence_entry(errors, entry, root, gate, label)

    _validate_evidence_fixture_links(errors, root, evidence, source_entries)

    references, catalog_errors = _historical_reference_catalog(root)
    errors.extend(catalog_errors)
    allowed_revisions = {legacy_revision}
    allowed_revisions.update(
        reference["revision"] for reference in references if reference["revision"]
    )
    for entry in source_entries:
        revision = entry.get("revision")
        if isinstance(revision, str) and revision not in allowed_revisions:
            errors.append(
                f"source entry {entry.get('path')} uses undeclared historical revision {revision}"
            )
    for reference in references:
        matches = [
            entry
            for entry in source_entries
            if isinstance(entry, dict)
            and entry.get("path") == reference["path"]
            and (
                reference["revision"] is None
                or entry.get("revision") == reference["revision"]
            )
            and (
                reference["symbol"] is None
                or (
                    isinstance(entry.get("symbols"), list)
                    and reference["symbol"] in entry["symbols"]
                )
            )
        ]
        if not matches:
            symbol = (
                f"::{reference['symbol']}" if reference["symbol"] else ""
            )
            revision = (
                f"@{reference['revision']}" if reference["revision"] else ""
            )
            errors.append(
                f"{reference['consumer']}: historical reference "
                f"{reference['path']}{symbol}{revision} is not covered by {PROVENANCE_RELATIVE}"
            )
    for entry in source_entries:
        if not isinstance(entry, dict):
            continue
        covered = any(
            reference["path"] == entry.get("path")
            and (
                reference["revision"] is None
                or reference["revision"] == entry.get("revision")
            )
            and (
                reference["symbol"] is None
                or (
                    isinstance(entry.get("symbols"), list)
                    and reference["symbol"] in entry["symbols"]
                )
            )
            for reference in references
        )
        if not covered:
            errors.append(
                f"source entry {entry.get('path')}@{entry.get('revision')} is not referenced by any consumer"
            )
    return errors


def validate_provenance(root: Path = ROOT, path: Path | None = None) -> list[str]:
    root = Path(root)
    ledger_path = Path(path) if path is not None else root / PROVENANCE_RELATIVE
    try:
        data = json.loads(ledger_path.read_text(encoding="utf-8"))
    except OSError as error:
        return [f"cannot read {PROVENANCE_RELATIVE}: {error}"]
    except json.JSONDecodeError as error:
        return [f"{PROVENANCE_RELATIVE} is not valid JSON: {error}"]
    return validate_provenance_data(data, root)


def _load_provenance_bundle(root: Path):
    root = Path(root)
    ledger_path = root / PROVENANCE_RELATIVE
    try:
        stat = ledger_path.stat()
    except OSError as error:
        return None, [f"cannot read {PROVENANCE_RELATIVE}: {error}"], {}
    key = (str(ledger_path.resolve()), stat.st_mtime_ns, stat.st_size)
    cached = _PROVENANCE_BUNDLE_CACHE.get(("bundle", key))
    if cached is not None:
        return cached
    try:
        data = json.loads(ledger_path.read_text(encoding="utf-8"))
    except OSError as error:
        bundle = (None, [f"cannot read {PROVENANCE_RELATIVE}: {error}"], {})
        _PROVENANCE_BUNDLE_CACHE[("bundle", key)] = bundle
        return bundle
    except json.JSONDecodeError as error:
        bundle = (None, [f"{PROVENANCE_RELATIVE} is not valid JSON: {error}"], {})
        _PROVENANCE_BUNDLE_CACHE[("bundle", key)] = bundle
        return bundle
    errors = validate_provenance_data(data, root)
    entry_map: dict[tuple, dict] = {}
    if isinstance(data, dict) and isinstance(data.get("sources"), list):
        for entry in data["sources"]:
            if isinstance(entry, dict):
                entry_map[
                    (entry.get("path"), entry.get("revision"))
                ] = entry
    bundle = (data, errors, entry_map)
    _PROVENANCE_BUNDLE_CACHE[("bundle", key)] = bundle
    return bundle


def _matching_historical_entries(
    root: Path, path_text: str, symbol: str | None = None, revision: str | None = None
):
    data, errors, entry_map = _load_provenance_bundle(root)
    if errors:
        return None, errors[0]
    matches = [
        entry
        for (path, entry_revision), entry in entry_map.items()
        if path == path_text
        and (revision is None or entry_revision == revision)
        and (
            symbol is None
            or (
                isinstance(entry.get("symbols"), list)
                and symbol in entry["symbols"]
            )
        )
    ]
    matches.sort(key=lambda entry: (entry.get("revision", ""), entry.get("symbol", "")))
    if revision is None and symbol is None and isinstance(data, dict):
        preferred = [
            entry
            for entry in matches
            if entry.get("revision") == data.get("legacyRevision")
        ]
        if preferred:
            matches = preferred + [entry for entry in matches if entry not in preferred]
    return matches, None


def resolve_historical_source(
    root: Path,
    path_text: str,
    symbol: str | None = None,
    revision: str | None = None,
) -> str | None:
    """Resolve a missing legacy source path against the local provenance ledger."""
    if not _safe_repository_path(path_text, HISTORICAL_SOURCE_PREFIX):
        return f"historical source {path_text!r} must be a repository-relative lib/src/devices path"
    matches, error = _matching_historical_entries(root, path_text, symbol, revision)
    if error:
        return f"provenance ledger is invalid: {error}"
    if not matches:
        symbol_part = f"::{symbol}" if symbol else ""
        revision_part = f"@{revision}" if revision else ""
        return (
            f"historical source {path_text}{symbol_part}{revision_part} is not covered by "
            f"{PROVENANCE_RELATIVE}"
        )
    return None


def lookup_historical_source(
    root: Path,
    path_text: str,
    revision: str | None = None,
    symbol: str | None = None,
):
    matches, error = _matching_historical_entries(root, path_text, symbol, revision)
    if error or not matches:
        return None
    return matches[0]


def check_historical_references(root: Path = ROOT) -> list[str]:
    """Verify every consumed historical source without git history or network."""
    root = Path(root)
    data, errors, _entry_map = _load_provenance_bundle(root)
    if errors:
        return list(errors)
    references, catalog_errors = _historical_reference_catalog(root)
    failures = list(catalog_errors)
    for reference in references:
        live = root / reference["path"]
        if live.is_file():
            if reference["symbol"]:
                try:
                    text = live.read_text(encoding="utf-8")
                except (OSError, UnicodeDecodeError) as error:
                    failures.append(
                        f"{reference['consumer']}: historical source {reference['path']} is unreadable: {error}"
                    )
                    continue
                if reference["symbol"] not in text:
                    failures.append(
                        f"{reference['consumer']}: live historical source {reference['path']} "
                        f"does not contain {reference['symbol']!r}"
                    )
            continue
        error = resolve_historical_source(
            root,
            reference["path"],
            reference["symbol"],
            reference["revision"],
        )
        if error:
            failures.append(f"{reference['consumer']}: {error}")
    return failures
