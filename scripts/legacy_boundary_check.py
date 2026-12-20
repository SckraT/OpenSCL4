#!/usr/bin/env python3
"""Fail-closed architectural boundary check for the modular OpenSCL4 clients.

The migration keeps the legacy protocol drivers, the former session API and
the monolithic desktop controller available as release paths.  The modular
clients must not grow new dependencies on them.  This check scans the modular
source paths and stops on any occurrence that is not covered by an explicit,
hand-maintained exception in scripts/legacy_boundary_allowlist.json.

What is checked automatically (source paths, not only Cargo packages)
---------------------------------------------------------------------
Protected consumer paths (Rust sources and their Cargo manifests):
  * core/crates/**           modular core (no legacy surface allowed)
  * transports/**            modular transports (no legacy surface allowed)
  * lib/src/client/**        shared client rules inside openscq30-lib; the
                             library also contains needed shared modules, so
                             the crate as a whole is never forbidden
  * desktop/src/pilot/**     Desktop modular pilot (Slint closed pilot)
  * android/src/modular/**   Android/UniFFI modular adapter
  * cli/**                   CLI, including its tests

Forbidden legacy targets, detected through direct imports, qualified paths,
renamed imports (aliases) and re-exports:
  * legacy-session    OpenSCQ30Session and its CLI helper openscq30_session
                      (lib/src/api/session.rs)
  * legacy-device     OpenSCQ30Device / OpenSCQ30DeviceRegistry and the
                      lib/src/api/device.rs surface
  * legacy-driver     the former driver modules crate::devices/** inside
                      openscq30-lib, and the driver factory device_registry
                      (lib/src/devices/**, including device_model.rs factory)
  * legacy-connection ConnectionBackends / RfcommBackend / RfcommConnection /
                      connection_backend (lib/src/connection_backend.rs)
  * legacy-controller the monolithic desktop controller module
                      (desktop/src/controller.rs) from desktop/src/pilot
  * legacy-gui        libcosmic / the openscq30-gui package from any protected
                      crate (manifest or source)

Allowed shared surfaces (not legacy dependencies):
  * openscq30_lib::storage (including 1.x migration helpers such as
    merge_legacy_profiles and stored_model_code)
  * DeviceModel and other public identities that outlive a driver
  * openscl4_models ModelDriver/registry and the modular core/session crates
  * openscq30_lib::client, settings, equalizer_profiles, connection descriptors

Identity of the exception registry
----------------------------------
Each exception names one consumer file, one rule and one concrete target with
an upper bound of occurrences, a category and a reason.  Directories, globs
and package names cannot be allowed.  A new call of a different legacy symbol
in an allowed file fails because its target has no exception; another call of
an already allowed symbol fails when it exceeds the recorded bound.  Removing a
dependency only lowers the count: it never fails, so a cleanup pull request
does not break its neighbours.  The bound is a ceiling, not an exact count, and
an unused entry is reported for manual pruning.

The allowlist is read-only for this checker.  It is never recomputed from the
current sources, neither locally nor in CI, so narrowing it after branches are
merged remains an explicit reviewed change by the integrator.

What remains for human review (not proven by this static check)
---------------------------------------------------------------
  * the still-shipping legacy paths themselves (gui/, lib/src/devices/**,
    lib/src/api/**, lib/src/connection_backend.rs, desktop/src/controller.rs,
    desktop/src/app/**), which are expected to reference legacy surfaces;
  * test oracles and fixtures that compare against legacy behavior in files
    outside the protected paths, and test code that inspects legacy source
    text (for example include_str! of controller.rs);
  * comments, documentation and string literals (deliberately ignored);
  * runtime/transitive reachability through shared modules such as
    lib/src/storage, which still use DeviceModel internally during migration;
  * generated bindings, Kotlin code under android/app/ and UI files.

Usage:
    python -B scripts/legacy_boundary_check.py --check
Exit codes: 0 green, 1 forbidden dependency or excess occurrence, 2 malformed
configuration or invocation.
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from collections import defaultdict
from dataclasses import dataclass
from pathlib import Path
from typing import Iterable

ROOT = Path(__file__).resolve().parents[1]
ALLOWLIST_RELATIVE = "scripts/legacy_boundary_allowlist.json"

PROTECTED_AREAS = (
    "core/crates/",
    "transports/",
    "lib/src/client/",
    "desktop/src/pilot/",
    "android/src/modular/",
    "cli/",
)

PROTECTED_MANIFESTS = (
    "lib/Cargo.toml",
    "desktop/Cargo.toml",
    "android/Cargo.toml",
    "cli/Cargo.toml",
)

MANIFEST_GLOBS = (
    "core/crates/*/Cargo.toml",
    "transports/*/Cargo.toml",
)

RULES = {
    "legacy-session",
    "legacy-device",
    "legacy-driver",
    "legacy-connection",
    "legacy-controller",
    "legacy-gui",
}

TARGET_DESCRIPTIONS = {
    "OpenSCQ30Session": "legacy session lib/src/api/session.rs (OpenSCQ30Session)",
    "openscq30_session": "legacy session helper cli/src/lib.rs (openscq30_session)",
    "OpenSCQ30Device": "legacy device trait lib/src/api/device.rs (OpenSCQ30Device)",
    "OpenSCQ30DeviceRegistry": "legacy device registry lib/src/api/device.rs (OpenSCQ30DeviceRegistry)",
    "api::session": "legacy session module lib/src/api/session.rs",
    "openscq30_lib::device": "legacy device module lib/src/api/device.rs",
    "crate::devices": "legacy driver module lib/src/devices/** (crate::devices)",
    "device_registry": "legacy driver factory device_registry (lib/src/devices/device_model.rs)",
    "ConnectionBackends": "legacy connection backend lib/src/connection_backend.rs (ConnectionBackends)",
    "RfcommBackend": "legacy connection backend trait RfcommBackend",
    "RfcommConnection": "legacy connection backend trait RfcommConnection",
    "connection_backend": "legacy connection backend lib/src/connection_backend.rs",
    "controller": "monolithic desktop controller desktop/src/controller.rs",
    "libcosmic": "legacy libcosmic client dependency",
    "openscq30-gui": "legacy libcosmic client crate openscq30-gui",
    "openscq30_lib::*": "glob import of the openscq30-lib crate root that re-exports legacy symbols",
}

UNIQUE_SYMBOLS = {
    "OpenSCQ30Session": ("legacy-session", "OpenSCQ30Session"),
    "openscq30_session": ("legacy-session", "openscq30_session"),
    "OpenSCQ30Device": ("legacy-device", "OpenSCQ30Device"),
    "OpenSCQ30DeviceRegistry": ("legacy-device", "OpenSCQ30DeviceRegistry"),
    "ConnectionBackends": ("legacy-connection", "ConnectionBackends"),
    "RfcommBackend": ("legacy-connection", "RfcommBackend"),
    "RfcommConnection": ("legacy-connection", "RfcommConnection"),
    "default_backends": ("legacy-connection", "connection_backend"),
    "device_registry": ("legacy-driver", "device_registry"),
    "demo_device_registry": ("legacy-driver", "device_registry"),
    "libcosmic": ("legacy-gui", "libcosmic"),
    "openscq30_gui": ("legacy-gui", "openscq30-gui"),
}

IDENTIFIER = re.compile(r"[A-Za-z_][A-Za-z0-9_]*")
TOKEN = re.compile(r"::|[A-Za-z_][A-Za-z0-9_]*|[^\sA-Za-z0-9_]")

LEGACY_USE_AFTER = {None, ";", "{", "}", "pub", ")", "]"}


class ConfigError(Exception):
    """The exception registry is missing, malformed or too broad."""


@dataclass(frozen=True)
class Token:
    text: str
    start: int
    line: int


@dataclass(frozen=True)
class Occurrence:
    path: str
    line: int
    rule: str
    target: str


@dataclass(frozen=True)
class Finding:
    path: str
    line: int
    rule: str
    target: str

    def message(self) -> str:
        if self.target.startswith("controller::"):
            description = f"monolithic desktop controller desktop/src/controller.rs ({self.target})"
        else:
            description = TARGET_DESCRIPTIONS.get(self.target, self.target)
        return (
            f"{self.path}:{self.line}: forbidden legacy dependency [{self.rule}] "
            f"on {self.target} ({description}); remove it or add a reviewed narrow "
            "entry to scripts/legacy_boundary_allowlist.json"
        )


@dataclass
class CheckResult:
    violations: list[Finding]
    unused: list[dict]
    exception_count: int
    allowed_occurrences: int
    checked_files: int
    occurrences_by_area: dict[str, int]


def load_allowlist(path: Path, root: Path) -> list[dict]:
    if not path.is_file():
        raise ConfigError(f"allowlist not found: {path}")
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as error:
        raise ConfigError(f"cannot read allowlist {path}: {error}") from error
    if not isinstance(data, dict) or data.get("schema") != 1:
        raise ConfigError("allowlist must be an object with schema = 1")
    exceptions = data.get("exceptions")
    if not isinstance(exceptions, list):
        raise ConfigError("allowlist.exceptions must be a list")
    seen: set[tuple[str, str, str]] = set()
    validated: list[dict] = []
    for index, entry in enumerate(exceptions):
        if not isinstance(entry, dict):
            raise ConfigError(f"exception #{index} must be an object")
        for field in ("path", "rule", "target", "max", "category", "reason"):
            if field not in entry:
                raise ConfigError(f"exception #{index} is missing {field}")
        path_value = entry["path"]
        rule = entry["rule"]
        target = entry["target"]
        maximum = entry["max"]
        category = entry["category"]
        reason = entry["reason"]
        if not isinstance(path_value, str) or not path_value.startswith(PROTECTED_AREAS):
            raise ConfigError(
                f"exception #{index} path {path_value!r} is outside the narrow protected file prefixes; "
                "directories and packages cannot be allowed"
            )
        if any(char in path_value for char in "*?[]\\") or not path_value.endswith((".rs", ".toml")):
            raise ConfigError(f"exception #{index} path {path_value!r} must name one concrete source or manifest file")
        if rule not in RULES:
            raise ConfigError(f"exception #{index} has unknown rule {rule!r}")
        if not isinstance(target, str) or not target or any(char in target for char in "*?[]"):
            raise ConfigError(f"exception #{index} target {target!r} must name one concrete legacy target")
        if isinstance(maximum, bool) or not isinstance(maximum, int) or maximum <= 0:
            raise ConfigError(f"exception #{index} max must be a positive integer")
        if not isinstance(category, str) or not category.strip():
            raise ConfigError(f"exception #{index} category must be a non-empty string")
        if not isinstance(reason, str) or not reason.strip():
            raise ConfigError(f"exception #{index} reason must be a non-empty string")
        key = (path_value, rule, target)
        if key in seen:
            raise ConfigError(f"duplicate exception for {path_value} {rule} {target}")
        seen.add(key)
        validated.append(entry)
    return validated


def strip_comments_and_strings(text: str) -> str:
    """Blank out comments and string/char literals, preserving offsets and newlines."""
    output: list[str] = []
    index = 0
    length = len(text)
    while index < length:
        char = text[index]
        nxt = text[index + 1] if index + 1 < length else ""
        if char == "/" and nxt == "/":
            while index < length and text[index] != "\n":
                output.append(" ")
                index += 1
            continue
        if char == "/" and nxt == "*":
            depth = 1
            output.append("  ")
            index += 2
            while index < length and depth:
                if text[index] == "/" and text[index + 1 : index + 2] == "*":
                    depth += 1
                    output.append("  ")
                    index += 2
                elif text[index] == "*" and text[index + 1 : index + 2] == "/":
                    depth -= 1
                    output.append("  ")
                    index += 2
                else:
                    output.append("\n" if text[index] == "\n" else " ")
                    index += 1
            continue
        if char == "r" and (nxt == '"' or nxt == "#"):
            probe = index + 1
            hashes = 0
            while probe < length and text[probe] == "#":
                hashes += 1
                probe += 1
            if probe < length and text[probe] == '"':
                close = '"' + "#" * hashes
                output.append(" " * (probe - index + 1))
                index = probe + 1
                while index < length and not text.startswith(close, index):
                    output.append("\n" if text[index] == "\n" else " ")
                    index += 1
                if index < length:
                    output.append(" " * len(close))
                    index += len(close)
                continue
        if char == '"':
            output.append(" ")
            index += 1
            while index < length:
                if text[index] == "\\":
                    output.append("  ")
                    index += 2
                    continue
                if text[index] == '"':
                    output.append(" ")
                    index += 1
                    break
                output.append("\n" if text[index] == "\n" else " ")
                index += 1
            continue
        if char == "'":
            match = re.match(r"'(\\.|[^\\'\n])'", text[index:])
            if match:
                output.append(" " * len(match.group(0)))
                index += len(match.group(0))
                continue
        output.append(char)
        index += 1
    return "".join(output)


def tokenize(cleaned: str) -> list[Token]:
    line_starts = [0]
    for match in re.finditer("\n", cleaned):
        line_starts.append(match.end())
    tokens: list[Token] = []
    line_index = 0
    for match in TOKEN.finditer(cleaned):
        text = match.group(0)
        position = match.start()
        while line_index + 1 < len(line_starts) and line_starts[line_index + 1] <= position:
            line_index += 1
        tokens.append(Token(text, position, line_index + 1))
    return tokens


def _is_identifier(text: str) -> bool:
    return bool(IDENTIFIER.fullmatch(text))


def parse_use_leaves(tokens: list[Token], start: int):
    """Parse a use tree starting after the use keyword until the semicolon."""
    leaves: list[tuple[list[tuple[str, int]], str | None]] = []
    index = start
    length = len(tokens)

    def parse_tree(prefix: list[tuple[str, int]]) -> None:
        nonlocal index
        segments: list[tuple[str, int]] = []
        if index < length and tokens[index].text == "::":
            index += 1
        while index < length:
            token = tokens[index]
            if _is_identifier(token.text) and token.text not in {"as", "use"}:
                segments.append((token.text, token.line))
                index += 1
                if index < length and tokens[index].text == "::":
                    index += 1
                    if index < length and tokens[index].text in {"{", "*"}:
                        break
                    continue
            break
        full = prefix + segments
        if index < length and tokens[index].text == "{":
            index += 1
            while index < length and tokens[index].text != "}":
                if tokens[index].text == ",":
                    index += 1
                    continue
                before = index
                parse_tree(full)
                if index == before:
                    index += 1
                if index < length and tokens[index].text == ",":
                    index += 1
            if index < length and tokens[index].text == "}":
                index += 1
            return
        if index < length and tokens[index].text == "*":
            index += 1
            if full:
                leaves.append((full + [("*", full[-1][1])], None))
            return
        alias: str | None = None
        if index < length and tokens[index].text == "as":
            index += 1
            if index < length and _is_identifier(tokens[index].text):
                alias = tokens[index].text
                index += 1
        if full:
            leaves.append((full, alias))

    end = start
    depth = 0
    while end < length:
        text = tokens[end].text
        if text == "{":
            depth += 1
        elif text == "}":
            depth = max(0, depth - 1)
        elif text == ";" and depth == 0:
            break
        end += 1
    if end >= length:
        return [], start + 1
    parse_tree([])
    return leaves, end


def _classify_path(segments: list[str], area_path: str) -> tuple[str, str] | None:
    if not segments:
        return None
    glob = segments[-1] == "*"
    if glob:
        segments = segments[:-1]
        if not segments:
            return None
    if segments == ["openscq30_lib"] and glob:
        return ("legacy-session", "openscq30_lib::*")
    for segment in segments:
        if segment in UNIQUE_SYMBOLS:
            return UNIQUE_SYMBOLS[segment]
    pairs = list(zip(segments, segments[1:]))
    if ("api", "session") in pairs:
        return ("legacy-session", "api::session")
    if ("api", "device") in pairs or segments[:2] == ["openscq30_lib", "device"]:
        return ("legacy-device", "openscq30_lib::device")
    if area_path.startswith("lib/") and segments[:2] == ["crate", "device"]:
        return ("legacy-device", "openscq30_lib::device")
    if "connection_backend" in segments:
        return ("legacy-connection", "connection_backend")
    if area_path.startswith("lib/") and segments[:2] == ["crate", "devices"]:
        return ("legacy-driver", "crate::devices")
    if segments[:2] == ["openscq30_lib", "devices"]:
        return ("legacy-driver", "crate::devices")
    if area_path.startswith("desktop/"):
        prefix = 0
        while prefix < len(segments) and segments[prefix] in {"crate", "self", "super"}:
            prefix += 1
        if prefix < len(segments) and segments[prefix] == "controller":
            member = segments[prefix + 1] if prefix + 1 < len(segments) else None
            target = f"controller::{member}" if member else "controller"
            return ("legacy-controller", target)
    return None


def scan_rust_source(relative: str, text: str) -> list[Occurrence]:
    cleaned = strip_comments_and_strings(text)
    tokens = tokenize(cleaned)
    occurrences: list[Occurrence] = []
    is_use_token = [False] * len(tokens)
    imports: dict[str, list[str]] = {}

    index = 0
    while index < len(tokens):
        token = tokens[index]
        if token.text == "use":
            previous = tokens[index - 1].text if index > 0 else None
            following = tokens[index + 1].text if index + 1 < len(tokens) else None
            if previous in LEGACY_USE_AFTER and following is not None and following != "<":
                leaves, end = parse_use_leaves(tokens, index + 1)
                if end < len(tokens) and tokens[end].text == ";":
                    for position in range(index, end + 1):
                        is_use_token[position] = True
                    for path_parts, alias in leaves:
                        segments = [name for name, _ in path_parts]
                        line = path_parts[0][1] if path_parts else token.line
                        classified = _classify_path(segments, relative)
                        if classified is not None:
                            rule, target = classified
                            occurrences.append(Occurrence(relative, line, rule, target))
                        imported_name = alias if alias else (segments[-1] if segments else None)
                        if imported_name and imported_name != "*":
                            imports[imported_name] = segments
                    index = end + 1
                    continue
        index += 1

    index = 0
    while index < len(tokens):
        if is_use_token[index]:
            index += 1
            continue
        token = tokens[index]
        if not _is_identifier(token.text):
            index += 1
            continue
        segments = [token.text]
        end = index
        cursor = index + 1
        while (
            cursor + 1 < len(tokens)
            and not is_use_token[cursor]
            and tokens[cursor].text == "::"
            and _is_identifier(tokens[cursor + 1].text)
        ):
            segments.append(tokens[cursor + 1].text)
            end = cursor + 1
            cursor += 2
        if segments[0] in imports:
            canonical = imports[segments[0]] + segments[1:]
        else:
            canonical = segments
        classified = _classify_path(canonical, relative)
        if classified is not None:
            rule, target = classified
            occurrences.append(Occurrence(relative, token.line, rule, target))
        index = end + 1
    return occurrences


def scan_manifest(relative: str, text: str) -> list[Occurrence]:
    occurrences: list[Occurrence] = []
    for number, raw_line in enumerate(text.splitlines(), 1):
        line = raw_line.split("#", 1)[0]
        for target in ("libcosmic", "openscq30-gui"):
            if re.search(rf"(?<![A-Za-z0-9_-]){re.escape(target)}(?![A-Za-z0-9_-])", line):
                occurrences.append(Occurrence(relative, number, "legacy-gui", target))
    return occurrences


def _protected_rust_files(root: Path) -> list[Path]:
    files: list[Path] = []
    for area in PROTECTED_AREAS:
        directory = root / area
        if not directory.is_dir():
            continue
        for path in sorted(directory.rglob("*.rs")):
            relative_parts = path.relative_to(root).parts
            if any(part in {".git", "target", "node_modules"} for part in relative_parts):
                continue
            files.append(path)
    return files


def _protected_manifests(root: Path) -> list[Path]:
    manifests: list[Path] = []
    for relative in PROTECTED_MANIFESTS:
        path = root / relative
        if path.is_file():
            manifests.append(path)
    for pattern in MANIFEST_GLOBS:
        for path in sorted(root.glob(pattern)):
            if path.is_file():
                manifests.append(path)
    return sorted(set(manifests))


def collect_occurrences(root: Path) -> tuple[list[Occurrence], int]:
    occurrences: list[Occurrence] = []
    files = _protected_rust_files(root)
    for path in files:
        relative = path.relative_to(root).as_posix()
        try:
            text = path.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError) as error:
            raise ConfigError(f"cannot read {relative}: {error}") from error
        occurrences.extend(scan_rust_source(relative, text))
    for path in _protected_manifests(root):
        relative = path.relative_to(root).as_posix()
        try:
            text = path.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError) as error:
            raise ConfigError(f"cannot read {relative}: {error}") from error
        occurrences.extend(scan_manifest(relative, text))
    return occurrences, len(files)


def check(root: Path, allowlist_path: Path | None = None) -> CheckResult:
    root = Path(root)
    if allowlist_path is None:
        allowlist_path = root / ALLOWLIST_RELATIVE
    exceptions = load_allowlist(Path(allowlist_path), root)
    allowances = {(entry["path"], entry["rule"], entry["target"]): entry for entry in exceptions}
    occurrences, checked_files = collect_occurrences(root)
    grouped: dict[tuple[str, str, str], list[Occurrence]] = defaultdict(list)
    for occurrence in occurrences:
        grouped[(occurrence.path, occurrence.rule, occurrence.target)].append(occurrence)

    violations: list[Finding] = []
    allowed_count = 0
    for key, items in sorted(grouped.items()):
        items.sort(key=lambda item: item.line)
        allowance = allowances.get(key)
        maximum = allowance["max"] if allowance else 0
        allowed_count += min(len(items), maximum)
        for item in items[maximum:]:
            violations.append(Finding(item.path, item.line, item.rule, item.target))
    violations.sort(key=lambda finding: (finding.path, finding.line, finding.rule, finding.target))

    unused = [entry for key, entry in sorted(allowances.items()) if not grouped.get(key)]
    occurrences_by_area: dict[str, int] = defaultdict(int)
    for occurrence in occurrences:
        for area in PROTECTED_AREAS:
            if occurrence.path.startswith(area):
                occurrences_by_area[area.rstrip("/")] += 1
                break
    return CheckResult(
        violations=violations,
        unused=unused,
        exception_count=len(exceptions),
        allowed_occurrences=allowed_count,
        checked_files=checked_files,
        occurrences_by_area=dict(occurrences_by_area),
    )


def main(argv: Iterable[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Check modular client paths against new legacy dependencies."
    )
    parser.add_argument("--check", action="store_true", help="fail on any uncovered legacy dependency")
    parser.add_argument("--root", type=Path, default=ROOT, help="repository root (defaults to this checkout)")
    parser.add_argument(
        "--allowlist",
        type=Path,
        default=None,
        help="explicit exception registry (defaults to scripts/legacy_boundary_allowlist.json)",
    )
    args = parser.parse_args(list(argv) if argv is not None else None)
    if not args.check:
        parser.print_help()
        return 2
    try:
        result = check(args.root, args.allowlist)
    except ConfigError as error:
        print(f"legacy boundary check configuration error: {error}", file=sys.stderr)
        return 2
    if result.violations:
        print(
            f"legacy boundary check failed: {len(result.violations)} forbidden legacy dependency "
            "occurrence(s) outside the explicit allowlist",
            file=sys.stderr,
        )
        for finding in result.violations:
            print(f"  {finding.message()}", file=sys.stderr)
        print(
            "Existing approved exceptions stay in scripts/legacy_boundary_allowlist.json; "
            "new dependencies must be removed from the modular path.",
            file=sys.stderr,
        )
        return 1
    print(
        f"legacy boundary check passed: {result.checked_files} protected source files, "
        f"{result.exception_count} exceptions covering {result.allowed_occurrences} allowed "
        f"legacy reference(s)"
    )
    if result.occurrences_by_area:
        summary = ", ".join(
            f"{area}: {count}" for area, count in sorted(result.occurrences_by_area.items())
        )
        print(f"allowed legacy references by protected area: {summary}")
    if result.unused:
        names = ", ".join(
            f"{entry['path']} -> {entry['rule']}/{entry['target']}" for entry in result.unused
        )
        print(f"unused allowlist entries may be pruned in a reviewed change: {names}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
