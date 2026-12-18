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
