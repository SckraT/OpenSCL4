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

Every protected area and every required protected manifest must exist; each
crate directory under core/crates and transports must have its Cargo.toml.
A missing or renamed protected directory, crate manifest or a super path that
leaves the known module depth is a configuration failure (exit 2), never an
empty green scan.

Forbidden legacy targets, detected through direct imports, qualified paths,
relative crate/self/super paths (including inline mod blocks), grouped imports,
glob imports, renamed imports (aliases, including an alias used by a later use
tree) and re-exports (named, module or glob pub use, declared inside or outside
the protected paths, for example in desktop/src/lib.rs or
desktop/src/pilot/app_catalog.rs; pub use declarations under lib/src/devices.rs
and lib/src/devices/** are skipped, see the human review notes below):
  * legacy-session          OpenSCQ30Session and its CLI helper openscq30_session
                            (lib/src/api/session.rs)
  * legacy-device           OpenSCQ30Device / OpenSCQ30DeviceRegistry and the
                            lib/src/api/device.rs surface
  * legacy-driver           the former driver modules crate::devices/** inside
                            openscq30-lib, and the driver factory
                            device_registry / demo_device_registry
                            (lib/src/devices/**, including device_model.rs).
                            A method call to device_registry or
                            demo_device_registry is a violation by default,
                            including calls written with a turbofish
                            (method::<T>(...)).  A qualified path to either
                            name through DeviceModel or through any alias of
                            it (DeviceModel::device_registry,
                            Model::demo_device_registry::<T>(...), with local
                            type aliases and cross-file re-exports resolved)
                            is a violation as well.  A method call is allowed
                            only when the
                            receiver is proven not to be DeviceModel: a
                            same-file binding annotation (fn/let/closure
                            parameter or struct field) whose resolved type is
                            neither DeviceModel nor an alias of it; the self
                            receiver of an impl block on a locally declared
                            struct/enum/union that defines an impl fn with that
                            name; or a let binding initialized from such a
                            local type.  Type names are resolved through the
                            file's imports, local type aliases, and cross-file
                            pub use re-exports and pub type aliases indexed
                            from lib/src, desktop/src, android/src and cli/src,
                            including chains of renamed re-exports.  Every
                            other receiver - if let/match/for patterns, helper
                            results, call chains such as
                            DeviceModel::from_code("...").device_registry(...),
                            unannotated locals, unresolved helpers - is a
                            violation, not a skip.
  * legacy-connection       ConnectionBackends / RfcommBackend /
                            RfcommConnection / connection_backend
                            (lib/src/connection_backend.rs)
  * legacy-controller       the monolithic desktop controller module
                            (desktop/src/controller.rs) from desktop/src/pilot
  * legacy-android-adapter  the former Android UniFFI adapter module
                            android/src/api.rs (new_session and its surface)
  * legacy-reexport         glob imports and glob re-exports that expose
                            legacy modules or the openscq30-lib crate root
  * legacy-gui              libcosmic / the openscq30-gui package from any
                            protected crate (manifest or source)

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
and package names cannot be allowed; protected client manifests cannot be
allowlisted at all.  A new call of a different legacy symbol in an allowed
file fails because its target has no exception; another call of an already
allowed symbol fails when it exceeds the recorded bound.  Removing a dependency
only lowers the count: it never fails, so a cleanup pull request does not break
its neighbours.  The bound is a ceiling, not an exact count, and an unused
entry (including one whose file was removed) is reported for manual pruning.

The allowlist is read-only for this checker.  It is never recomputed from the
current sources, neither locally nor in CI, so narrowing it after branches are
merged remains an explicit reviewed change by the integrator.

What remains for human review (not proven by this static check)
---------------------------------------------------------------
  * the still-shipping legacy paths themselves (gui/, lib/src/devices/**,
    lib/src/api/**, lib/src/connection_backend.rs, desktop/src/controller.rs,
    desktop/src/app/**), which are expected to reference legacy surfaces;
  * desktop/src/pilot's use of crate::app::{tray, tray_panel, tray_panel_host}
    and related crate::app items for the shared notification-area, Config,
    Presentation and TrayBinding behavior.  This is an intentional shared
    surface between the two desktop windows, so it is not blocked
    automatically; however desktop/src/app modules still import
    crate::controller::{Command, DeviceSnapshot}, therefore any change to this
    coupling or to the pilot's backend/tray wiring requires review of both
    windows (see REVIEW_ONLY_DEPENDENCIES);
  * test oracles and fixtures that compare against legacy behavior in files
    outside the protected paths, and test code that inspects legacy source
    text (for example include_str! of controller.rs);
  * comments, documentation and string literals (deliberately ignored);
  * runtime/transitive reachability through shared modules such as
    lib/src/storage, which still use DeviceModel internally during migration;
  * module depth is derived from the source file path; a #[path = "..."]
    mod ...; attribute that changes the module depth (for example
    desktop/src/pilot/app_wiring.rs loading app_wiring_backend.rs, or the
    #[path] wiring in cli/tests and core/crates tests) is not modelled, so
    relative self/super paths in such files are reviewed manually.  This
    gap is fail-open in one direction: desktop/src/lib.rs with
    #[path = "pilot/nested/evil.rs"] mod deep; gives evil.rs the real
    module path crate::deep, so "use super::controller::Failure;" reaches
    crate::controller, while the path-derived depth resolves it to
    desktop_crate::pilot::nested::controller and reports nothing.  The
    opposite direction stays fail-closed: when the path-derived depth is
    shallower than the real module depth, a super chain past the modelled
    crate root raises ConfigError (exit 2).  Closing the first direction
    requires #[path]-aware module depth; rejecting relative super paths in
    every file that might be #[path]-loaded is not viable because the real
    tree has such files (desktop/src/pilot/app_wiring_backend.rs uses
    super:: routinely, so a blanket rejection would break the green scan);
  * cross-file re-export and pub type alias chains are indexed only from
    lib/src, desktop/src, android/src and cli/src; declarations in
    core/crates/**, transports/** and cli/tests/** are not indexed for alias
    resolution (protected files there are still scanned for forbidden
    imports and paths, and allowlisted only through the exception registry).
    cli/tests/** remains reachable because cli/Cargo.toml depends on
    openscq30-lib, while core/crates/** and transports/** would need a new
    Cargo dependency before such an alias could be reached;
  * pub use declarations in lib/src/devices.rs and lib/src/devices/** are
    not collected into the re-export index (LEGACY_REEXPORT_SKIP_PREFIXES):
    those paths are the legacy driver modules and are expected to reference
    each other; their declared module metadata is still recorded and direct
    crate::devices paths are still classified, while anything re-exported
    only through those declarations is reviewed manually instead of being
    resolved through the re-export index;
  * a reference to device_registry / demo_device_registry taken without a
    call (no following call parentheses, with or without a turbofish) is not
    treated as a method call;
  * generated bindings, Kotlin code under android/app/ and UI files.

Usage:
    python -B scripts/legacy_boundary_check.py --check
Exit codes: 0 green, 1 forbidden dependency or excess occurrence, 2 malformed
configuration, invocation or missing protected coverage.
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from collections import defaultdict
from dataclasses import dataclass
from pathlib import Path
from typing import Callable, Iterable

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

MANIFEST_CRATE_ROOTS = (
    "core/crates",
    "transports",
)

LIB_CRATE = "lib_crate"
DESKTOP_CRATE = "desktop_crate"
ANDROID_CRATE = "android_crate"
CLI_CRATE = "cli_crate"

RULES = {
    "legacy-session",
    "legacy-device",
    "legacy-driver",
    "legacy-connection",
    "legacy-controller",
    "legacy-android-adapter",
    "legacy-reexport",
    "legacy-gui",
}

TARGET_DESCRIPTIONS = {
    "OpenSCQ30Session": "legacy session lib/src/api/session.rs (OpenSCQ30Session)",
    "openscq30_session": "legacy session helper cli/src/lib.rs (openscq30_session)",
    "OpenSCQ30Device": "legacy device trait lib/src/api/device.rs (OpenSCQ30Device)",
    "OpenSCQ30DeviceRegistry": "legacy device registry lib/src/api/device.rs (OpenSCQ30DeviceRegistry)",
    "api::session": "legacy session module lib/src/api/session.rs",
    "api::*": "glob import of the legacy API module lib/src/api/** (session/device)",
    "crate::*": "glob import of the openscq30-lib crate root that re-exports legacy symbols",
    "openscq30_lib::device": "legacy device module lib/src/api/device.rs",
    "openscq30_lib::*": "glob import of the openscq30-lib crate root that re-exports legacy symbols",
    "crate::devices": "legacy driver module lib/src/devices/** (crate::devices)",
    "device_registry": "legacy driver factory device_registry (lib/src/devices/device_model.rs)",
    "ConnectionBackends": "legacy connection backend lib/src/connection_backend.rs (ConnectionBackends)",
    "RfcommBackend": "legacy connection backend trait RfcommBackend",
    "RfcommConnection": "legacy connection backend trait RfcommConnection",
    "connection_backend": "legacy connection backend lib/src/connection_backend.rs",
    "controller": "monolithic desktop controller desktop/src/controller.rs",
    "android::api": "former Android UniFFI adapter android/src/api.rs",
    "libcosmic": "legacy libcosmic client dependency",
    "openscq30-gui": "legacy libcosmic client crate openscq30-gui",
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
    "libcosmic": ("legacy-gui", "libcosmic"),
    "openscq30_gui": ("legacy-gui", "openscq30-gui"),
}

DRIVER_FACTORY_NAMES = {"device_registry", "demo_device_registry"}

REVIEW_ONLY_DEPENDENCIES = (
    {
        "consumer": "desktop/src/pilot/**",
        "target": "crate::app::{tray, tray_panel, tray_panel_host} and crate::config/presentation",
        "why_review": (
            "Intentional shared notification-area, Config, Presentation and TrayBinding surface "
            "between the release window and the closed pilot; desktop/src/app modules still import "
            "crate::controller::{Command, DeviceSnapshot}, so changes to this coupling or to the "
            "pilot backend/tray wiring require review of both windows rather than an automatic block."
        ),
    },
)

IDENTIFIER = re.compile(r"[A-Za-z_][A-Za-z0-9_]*")
TOKEN = re.compile(r"::|[A-Za-z_][A-Za-z0-9_]*|[^\sA-Za-z0-9_]")

LEGACY_USE_AFTER = {None, ";", "{", "}", "pub", ")", "]"}

EXTERNAL_CRATE_PREFIXES = {"openscq30_lib", "openscq30_gui", "libcosmic"}

LEGACY_REEXPORT_SKIP_PREFIXES = ("lib/src/devices.rs", "lib/src/devices/")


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
class UseLeaf:
    index: int
    end: int
    segments: tuple[str, ...]
    line: int
    alias: str | None
    inline_parts: tuple[str, ...]
    is_pub: bool


@dataclass
class ReexportIndex:
    named: dict[tuple[str, tuple[str, ...], str], list[str]]
    wildcards: dict[tuple[str, tuple[str, ...]], list[list[str]]]
    children: dict[tuple[str, tuple[str, ...]], set[str]]
    device_model: dict[tuple[str, tuple[str, ...], str], list[str]]


@dataclass
class ModuleInfo:
    names: set[str]
    has_glob: bool


@dataclass(frozen=True)
class Finding:
    path: str
    line: int
    rule: str
    target: str

    def message(self) -> str:
        if self.target.startswith("controller::"):
            description = f"monolithic desktop controller desktop/src/controller.rs ({self.target})"
        elif self.target.startswith("android::api"):
            description = f"former Android UniFFI adapter android/src/api.rs ({self.target})"
        else:
            description = TARGET_DESCRIPTIONS.get(self.target, self.target)
        if self.path.endswith(".toml"):
            action = "remove it; protected client manifests cannot be allowlisted"
        else:
            action = (
                "remove it or add a reviewed narrow entry to "
                "scripts/legacy_boundary_allowlist.json"
            )
        return (
            f"{self.path}:{self.line}: forbidden legacy dependency [{self.rule}] "
            f"on {self.target} ({description}); {action}"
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
                f"exception #{index} path {path_value!r} is outside the narrow protected source file prefixes; "
                "directories, packages and protected manifests cannot be allowed"
            )
        if any(char in path_value for char in "*?[]\\") or not path_value.endswith(".rs"):
            raise ConfigError(f"exception #{index} path {path_value!r} must name one concrete source file")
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


def inline_module_contexts(tokens: list[Token]) -> list[tuple[str, ...]]:
    """Track the inline mod blocks that enclose every token."""
    contexts: list[tuple[str, ...]] = []
    stack: list[tuple[int, str]] = []
    current: list[str] = []
    depth = 0
    pending: str | None = None
    for index, token in enumerate(tokens):
        if (
            token.text == "mod"
            and index + 2 < len(tokens)
            and _is_identifier(tokens[index + 1].text)
            and tokens[index + 2].text == "{"
        ):
            pending = tokens[index + 1].text
        elif token.text == "{":
            depth += 1
            if pending is not None:
                stack.append((depth, pending))
                current.append(pending)
                pending = None
        elif token.text == "}":
            if stack and stack[-1][0] == depth:
                stack.pop()
                current.pop()
            depth = max(0, depth - 1)
        contexts.append(tuple(current))
    return contexts


def _is_identifier(text: str) -> bool:
    return bool(IDENTIFIER.fullmatch(text))


def _module_parts(tail: str) -> list[str]:
    parts = tail.split("/")
    filename = parts[-1]
    stem = filename[:-3] if filename.endswith(".rs") else filename
    directories = parts[:-1]
    if stem == "mod":
        return directories
    if stem in {"lib", "main"} and not directories:
        return []
    return directories + [stem]


def _cli_test_module_parts(tail: str) -> list[str]:
    parts = tail.split("/")
    if len(parts) == 1:
        return []
    relative = "/".join(parts[1:])
    if relative == "main.rs":
        return []
    return _module_parts(relative)


def module_context(relative: str) -> tuple[str, list[str]]:
    path = relative.replace("\\", "/")
    match = re.match(r"^(lib|desktop|android|cli)/src/(.*\.rs)$", path)
    if match:
        crate_id = {
            "lib": LIB_CRATE,
            "desktop": DESKTOP_CRATE,
            "android": ANDROID_CRATE,
            "cli": CLI_CRATE,
        }[match.group(1)]
        return crate_id, _module_parts(match.group(2))
    match = re.match(r"^cli/tests/(.*\.rs)$", path)
    if match:
        return "cli_test_crate", _cli_test_module_parts(match.group(1))
    match = re.match(r"^core/crates/([^/]+)/src/(.*\.rs)$", path)
    if match:
        return f"core_{match.group(1)}_crate", _module_parts(match.group(2))
    match = re.match(r"^transports/([^/]+)/src/(.*\.rs)$", path)
    if match:
        return f"transport_{match.group(1)}_crate", _module_parts(match.group(2))
    return "external_crate", []


def resolve_path(
    segments: list[str],
    relative: str,
    inline_parts: tuple[str, ...] = (),
) -> list[str]:
    if not segments:
        return []
    crate_id, base_parts = module_context(relative)
    module_parts = list(base_parts) + list(inline_parts)
    first = segments[0]
    if first == "crate":
        return [crate_id] + segments[1:]
    if first == "self":
        return [crate_id] + module_parts + segments[1:]
    if first == "super":
        parts = list(module_parts)
        rest = list(segments)
        while rest and rest[0] == "super":
            if not parts:
                raise ConfigError(
                    f"cannot resolve relative path {'::'.join(segments)} in {relative}: "
                    "super goes beyond the known crate root module depth"
                )
            parts.pop()
            rest = rest[1:]
        return [crate_id] + parts + rest
    if first in EXTERNAL_CRATE_PREFIXES:
        return list(segments)
    return [crate_id] + module_parts + list(segments)


def apply_reexports(
    segments: list[str],
    index: ReexportIndex,
    use_wildcards: bool = True,
) -> list[str]:
    if not index.named and not index.wildcards:
        return segments
    if not segments:
        return segments
    mapped = list(segments)
    seen: set[tuple[str, ...]] = set()
    for _ in range(8):
        current = tuple(mapped)
        if current in seen:
            break
        seen.add(current)
        crate_id = mapped[0]
        lookup_crate = LIB_CRATE if crate_id == "openscq30_lib" else crate_id
        rest = mapped[1:]
        replaced = False
        for position in range(len(rest) - 1, -1, -1):
            key = (lookup_crate, tuple(rest[:position]), rest[position])
            if key in index.named:
                mapped = list(index.named[key]) + rest[position + 1 :]
                replaced = True
                break
        if replaced or not use_wildcards:
            if not replaced:
                break
            continue
        for position in range(len(rest) - 1, -1, -1):
            module_key = (lookup_crate, tuple(rest[:position]))
            targets = index.wildcards.get(module_key)
            if not targets:
                continue
            name = rest[position]
            if name in index.children.get(module_key, set()):
                continue
            for target in targets:
                target_rest = target[1:] if target else []
                if target_rest and rest[: len(target_rest)] == target_rest:
                    continue
                candidate = list(target) + [name] + rest[position + 1 :]
                if tuple(candidate) == current:
                    continue
                mapped = candidate
                replaced = True
                break
            if replaced:
                break
        if not replaced:
            break
    return mapped


def _classify_normalized(segments: list[str], glob: bool) -> tuple[str, str] | None:
    if not segments:
        return None
    for segment in segments:
        if segment in UNIQUE_SYMBOLS:
            return UNIQUE_SYMBOLS[segment]
    if glob:
        if segments == ["openscq30_lib"]:
            return ("legacy-reexport", "openscq30_lib::*")
        if segments == [LIB_CRATE]:
            return ("legacy-reexport", "crate::*")
        if segments[0] in {LIB_CRATE, "openscq30_lib"} and segments[1:] == ["api"]:
            return ("legacy-reexport", "api::*")
    if segments[0] == ANDROID_CRATE and len(segments) >= 2 and segments[1] == "api":
        if len(segments) >= 3:
            target = f"android::api::{segments[2]}"
        else:
            target = "android::api::*" if glob else "android::api"
        return ("legacy-android-adapter", target)
    if segments[0] == DESKTOP_CRATE and len(segments) >= 2 and segments[1] == "controller":
        member = segments[2] if len(segments) >= 3 else None
        target = f"controller::{member}" if member else "controller"
        return ("legacy-controller", target)
    if segments[0] in {LIB_CRATE, "openscq30_lib"} and len(segments) >= 2:
        rest = segments[1:]
        if rest[:1] == ["devices"]:
            if rest == ["devices", "DeviceModel"] or rest[:3] == [
                "devices",
                "device_model",
                "DeviceModel",
            ]:
                return None
            return ("legacy-driver", "crate::devices")
        if rest[:1] == ["device"] or rest[:2] == ["api", "device"]:
            return ("legacy-device", "openscq30_lib::device")
        if rest[:2] == ["api", "session"]:
            return ("legacy-session", "api::session")
        if rest[:1] == ["connection_backend"]:
            return ("legacy-connection", "connection_backend")
    if "connection_backend" in segments:
        return ("legacy-connection", "connection_backend")
    if "api" in segments and "session" in segments:
        pairs = list(zip(segments, segments[1:]))
        if ("api", "session") in pairs:
            return ("legacy-session", "api::session")
    if len(segments) > 1 and segments[-1] in DRIVER_FACTORY_NAMES and "DeviceModel" in segments:
        return ("legacy-driver", "device_registry")
    return None


def _classify_absolute(
    segments: list[str],
    glob: bool,
    reexports: ReexportIndex,
    local_type_aliases: set[tuple[str, ...]] | None = None,
) -> tuple[str, str] | None:
    if not segments:
        return None
    normalized = apply_reexports(segments, reexports)
    if len(normalized) > 1 and normalized[-1] in DRIVER_FACTORY_NAMES:
        prefix = normalized[:-1]
        if _path_is_device_model(prefix, reexports) or (
            local_type_aliases is not None
            and tuple(prefix) in local_type_aliases
        ):
            return ("legacy-driver", "device_registry")
    return _classify_normalized(normalized, glob)


def _device_model_target(
    segments: list[str], index: ReexportIndex
) -> list[str] | None:
    """Resolve a canonical path through re-exports and DeviceModel aliases."""
    if not segments:
        return None
    mapped = apply_reexports(segments, index)
    for _ in range(8):
        if "DeviceModel" in mapped:
            return mapped
        crate_id = mapped[0]
        lookup_crate = LIB_CRATE if crate_id == "openscq30_lib" else crate_id
        rest = mapped[1:]
        replaced = False
        for position in range(len(rest) - 1, -1, -1):
            key = (lookup_crate, tuple(rest[:position]), rest[position])
            target = index.device_model.get(key)
            if target is not None:
                mapped = list(target) + rest[position + 1 :]
                replaced = True
                break
        if not replaced:
            break
    return mapped if "DeviceModel" in mapped else None


def _path_is_device_model(segments: list[str], index: ReexportIndex) -> bool:
    return _device_model_target(segments, index) is not None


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
        if len(full) > 1 and full[-1][0] == "self":
            full = full[:-1]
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


def _has_pub_modifier(tokens: list[Token], index: int) -> bool:
    previous = index - 1
    if previous < 0:
        return False
    if tokens[previous].text == "pub":
        return True
    if tokens[previous].text == ")":
        depth = 1
        cursor = previous - 1
        while cursor >= 0 and depth:
            if tokens[cursor].text == ")":
                depth += 1
            elif tokens[cursor].text == "(":
                depth -= 1
            cursor -= 1
        return cursor >= 0 and tokens[cursor].text == "pub"
    return False


def _is_pub_use(tokens: list[Token], use_index: int) -> bool:
    return _has_pub_modifier(tokens, use_index)


def _iter_use_statements(tokens: list[Token]):
    index = 0
    while index < len(tokens):
        token = tokens[index]
        if token.text == "use":
            previous = tokens[index - 1].text if index > 0 else None
            following = tokens[index + 1].text if index + 1 < len(tokens) else None
            if previous in LEGACY_USE_AFTER and following is not None and following != "<":
                leaves, end = parse_use_leaves(tokens, index + 1)
                if end < len(tokens) and tokens[end].text == ";":
                    yield index, end, leaves
                    index = end + 1
                    continue
        index += 1


def collect_use_leaves(
    tokens: list[Token],
    inline_contexts: list[tuple[str, ...]],
) -> list[UseLeaf]:
    leaves: list[UseLeaf] = []
    for index, end, parsed in _iter_use_statements(tokens):
        is_pub = _is_pub_use(tokens, index)
        inline_parts = inline_contexts[index] if index < len(inline_contexts) else ()
        for path_parts, alias in parsed:
            segments = tuple(name for name, _ in path_parts)
            if not segments:
                continue
            line = path_parts[0][1] if path_parts else tokens[index].line
            leaves.append(
                UseLeaf(index, end, segments, line, alias, inline_parts, is_pub)
            )
    return leaves


def _resolve_import_segments(
    segments: list[str],
    relative: str,
    inline_parts: tuple[str, ...],
    imports: dict[str, list[str]],
) -> list[str]:
    if not segments:
        return []
    first = segments[0]
    if first in imports:
        return imports[first] + list(segments[1:])
    return resolve_path(segments, relative, inline_parts)


def _resolve_imports(
    relative: str,
    leaves: list[UseLeaf],
) -> tuple[list[list[str]], dict[str, list[str]]]:
    declared_names: set[str] = set()
    for leaf in leaves:
        if leaf.alias:
            declared_names.add(leaf.alias)
        elif leaf.segments and leaf.segments[-1] != "*":
            declared_names.add(leaf.segments[-1])
    imports: dict[str, list[str]] = {}
    resolved: list[list[str]] = [[] for _ in leaves]
    remaining = list(range(len(leaves)))
    passes = 0
    while remaining and passes <= len(leaves) + 1:
        passes += 1
        progressed = False
        next_remaining: list[int] = []
        for position in remaining:
            leaf = leaves[position]
            segments = list(leaf.segments)
            first = segments[0]
            glob = segments[-1] == "*"
            own_name = leaf.alias if leaf.alias else (segments[-1] if not glob else None)
            if first in declared_names and first not in imports and first != own_name:
                next_remaining.append(position)
                continue
            base_segments = segments[:-1] if glob else segments
            canonical = _resolve_import_segments(
                base_segments, relative, leaf.inline_parts, imports
            )
            resolved[position] = canonical
            name = own_name
            if name:
                imports[name] = canonical
            progressed = True
        remaining = next_remaining
        if not progressed:
            break
    if remaining:
        lines = ", ".join(str(leaves[position].line) for position in remaining)
        raise ConfigError(
            f"cannot resolve import aliases in {relative} at line(s) {lines}: "
            "cyclic or unknown alias prefix"
        )
    return resolved, imports


def _matching_token(
    tokens: list[Token], start: int, opening: str, closing: str
) -> int | None:
    depth = 0
    for cursor in range(start, len(tokens)):
        text = tokens[cursor].text
        if text == opening:
            depth += 1
        elif text == closing:
            depth -= 1
            if depth == 0:
                return cursor
    return None


def _split_top_level(
    tokens: list[Token], start: int, end: int
) -> list[tuple[int, int]]:
    segments: list[tuple[int, int]] = []
    segment_start = start
    depth = 0
    for cursor in range(start, end):
        text = tokens[cursor].text
        if text in {"(", "[", "{", "<"}:
            depth += 1
        elif text in {")", "]", "}", ">"}:
            depth = max(0, depth - 1)
        elif text == "," and depth == 0:
            segments.append((segment_start, cursor))
            segment_start = cursor + 1
    segments.append((segment_start, end))
    return segments


TypeResolver = Callable[[list[str], int], bool]


def _type_path_chains(
    tokens: list[Token], start: int, end: int
) -> list[tuple[list[str], int]]:
    chains: list[tuple[list[str], int]] = []
    cursor = start
    while cursor < end:
        text = tokens[cursor].text
        if _is_identifier(text) and (
            cursor == 0 or tokens[cursor - 1].text not in {"::", "."}
        ):
            segments = [text]
            probe = cursor + 1
            while (
                probe + 1 < end
                and tokens[probe].text == "::"
                and _is_identifier(tokens[probe + 1].text)
            ):
                segments.append(tokens[probe + 1].text)
                probe += 2
            chains.append((segments, cursor))
            cursor = probe
        else:
            cursor += 1
    return chains


def _type_alias_declarations(
    tokens: list[Token], is_use_token: list[bool]
) -> list[tuple[str, int, int, int]]:
    aliases: list[tuple[str, int, int, int]] = []
    for index, token in enumerate(tokens):
        if is_use_token[index] or token.text != "type":
            continue
        if index + 1 >= len(tokens) or not _is_identifier(tokens[index + 1].text):
            continue
        alias = tokens[index + 1].text
        cursor = index + 2
        while cursor < len(tokens) and tokens[cursor].text not in {"=", ";"}:
            cursor += 1
        if cursor >= len(tokens) or tokens[cursor].text != "=":
            continue
        start = cursor + 1
        end = start
        depth = 0
        while end < len(tokens):
            text = tokens[end].text
            if depth == 0 and text == ";":
                break
            if text in {"(", "[", "{", "<"}:
                depth += 1
            elif text in {")", "]", "}", ">"}:
                depth = max(0, depth - 1)
            end += 1
        aliases.append((alias, start, end, index))
    return aliases


def _device_model_type_names(
    tokens: list[Token],
    is_use_token: list[bool],
    imports: dict[str, list[str]],
    reexports: ReexportIndex,
    resolver: TypeResolver,
) -> set[str]:
    names = {"DeviceModel"}
    for name, canonical in imports.items():
        if _path_is_device_model(canonical, reexports):
            names.add(name)
    aliases: list[tuple[str, int, int]] = [
        (alias, start, end)
        for alias, start, end, _declaration in _type_alias_declarations(
            tokens, is_use_token
        )
    ]
    for _ in range(4):
        changed = False
        for alias, start, end in aliases:
            if alias in names:
                continue
            if _type_contains_device_model(tokens, start, names, end, resolver):
                names.add(alias)
                changed = True
        if not changed:
            break
    return names


def _type_contains_device_model(
    tokens: list[Token],
    start: int,
    type_names: set[str],
    end: int | None = None,
    resolver: TypeResolver | None = None,
) -> bool:
    limit = len(tokens) if end is None else min(end, len(tokens))
    depth = 0
    cursor = start
    while cursor < limit:
        text = tokens[cursor].text
        if depth == 0 and text in {",", ")", ";", "=", "{", "where", "|"}:
            break
        if text == "<":
            depth += 1
        elif text == ">":
            depth = max(0, depth - 1)
        if _is_identifier(text):
            if text in type_names:
                return True
            if resolver is not None and (
                cursor == 0 or tokens[cursor - 1].text != "::"
            ):
                segments = [text]
                probe = cursor + 1
                while (
                    probe + 1 < limit
                    and tokens[probe].text == "::"
                    and _is_identifier(tokens[probe + 1].text)
                ):
                    segments.append(tokens[probe + 1].text)
                    probe += 2
                if len(segments) > 1 and resolver(segments, cursor):
                    return True
        cursor += 1
    return False


def _expression_contains_device_model(
    tokens: list[Token],
    start: int,
    type_names: set[str],
    device_model_functions: set[str],
    device_model_bindings: set[str],
    resolver: TypeResolver | None = None,
) -> bool:
    depth = 0
    cursor = start
    while cursor < len(tokens):
        text = tokens[cursor].text
        if depth == 0 and text in {";", ","}:
            break
        if text in {"(", "[", "{", "<"}:
            depth += 1
        elif text in {")", "]", "}", ">"}:
            depth = max(0, depth - 1)
        if _is_identifier(text):
            if text in type_names or text in device_model_bindings:
                return True
            if (
                text in device_model_functions
                and cursor + 1 < len(tokens)
                and tokens[cursor + 1].text == "("
            ):
                return True
            if resolver is not None and (
                cursor == 0 or tokens[cursor - 1].text != "::"
            ):
                segments = [text]
                probe = cursor + 1
                while (
                    probe + 1 < len(tokens)
                    and tokens[probe].text == "::"
                    and _is_identifier(tokens[probe + 1].text)
                ):
                    segments.append(tokens[probe + 1].text)
                    probe += 2
                if len(segments) > 1 and resolver(segments, cursor):
                    return True
        cursor += 1
    return False


def _annotation_in_segment(
    tokens: list[Token], start: int, end: int
) -> tuple[str, int] | None:
    depth = 0
    for cursor in range(start, end):
        text = tokens[cursor].text
        if text in {"(", "[", "{", "<"}:
            depth += 1
        elif text in {")", "]", "}", ">"}:
            depth = max(0, depth - 1)
        elif text == ":" and depth == 0:
            if cursor > start and _is_identifier(tokens[cursor - 1].text):
                name = tokens[cursor - 1].text
                if name not in {"self", "_"}:
                    return name, cursor + 1
            return None
    return None


def _leading_identifier(tokens: list[Token], start: int) -> str | None:
    cursor = start
    while cursor < len(tokens) and tokens[cursor].text in {"&", "mut"}:
        cursor += 1
    if cursor < len(tokens) and _is_identifier(tokens[cursor].text):
        return tokens[cursor].text
    return None


def _call_open_after(tokens: list[Token], end: int) -> int | None:
    """Return the '(' of a call after `end`, allowing a `::<...>` turbofish."""
    cursor = end + 1
    if (
        cursor + 1 < len(tokens)
        and tokens[cursor].text == "::"
        and tokens[cursor + 1].text == "<"
    ):
        depth = 0
        probe = cursor + 1
        while probe < len(tokens):
            text = tokens[probe].text
            if text == "<":
                depth += 1
            elif text == ">":
                if probe > cursor + 1 and tokens[probe - 1].text == "-":
                    probe += 1
                    continue
                depth -= 1
                if depth == 0:
                    break
            elif depth == 0 and text in {";", "{", "}", ")"}:
                return None
            probe += 1
        if probe >= len(tokens) or depth != 0:
            return None
        cursor = probe + 1
    if cursor < len(tokens) and tokens[cursor].text == "(":
        return cursor
    return None


def _local_type_names(tokens: list[Token], is_use_token: list[bool]) -> set[str]:
    names: set[str] = set()
    for index, token in enumerate(tokens):
        if is_use_token[index] or token.text not in {"struct", "enum", "union", "type"}:
            continue
        if index + 1 < len(tokens) and _is_identifier(tokens[index + 1].text):
            names.add(tokens[index + 1].text)
    return names


def _impl_blocks(
    tokens: list[Token], is_use_token: list[bool]
) -> list[tuple[int, int, str | None]]:
    blocks: list[tuple[int, int, str | None]] = []
    for index, token in enumerate(tokens):
        if is_use_token[index] or token.text != "impl":
            continue
        cursor = index + 1
        depth = 0
        candidates: list[str] = []
        while cursor < len(tokens):
            text = tokens[cursor].text
            if text == "<":
                depth += 1
            elif text == ">":
                depth = max(0, depth - 1)
            elif depth == 0 and text == "for":
                candidates = []
            elif depth == 0 and text in {"{", "where", ";"}:
                break
            elif (
                depth == 0
                and _is_identifier(text)
                and cursor > 0
                and tokens[cursor - 1].text != "::"
            ):
                candidates.append(text)
            cursor += 1
        if cursor >= len(tokens) or tokens[cursor].text != "{":
            continue
        close = _matching_token(tokens, cursor, "{", "}")
        if close is None:
            continue
        blocks.append((cursor, close, candidates[-1] if candidates else None))
    return blocks


def _local_factory_types(
    tokens: list[Token],
    is_use_token: list[bool],
    local_types: set[str],
    type_names: set[str],
) -> set[str]:
    result: set[str] = set()
    for start, end, type_name in _impl_blocks(tokens, is_use_token):
        if not type_name or type_name not in local_types or type_name in type_names:
            continue
        for cursor in range(start, end):
            if (
                tokens[cursor].text == "fn"
                and cursor + 1 < end
                and tokens[cursor + 1].text in DRIVER_FACTORY_NAMES
            ):
                result.add(type_name)
                break
    return result


def _device_model_functions(
    tokens: list[Token],
    is_use_token: list[bool],
    type_names: set[str],
    resolver: TypeResolver | None = None,
) -> set[str]:
    functions: set[str] = set()
    for index, token in enumerate(tokens):
        if is_use_token[index] or token.text != "fn":
            continue
        if index + 1 >= len(tokens) or not _is_identifier(tokens[index + 1].text):
            continue
        name = tokens[index + 1].text
        open_index = index + 2
        while open_index < len(tokens) and tokens[open_index].text not in {"(", ";", "{"}:
            open_index += 1
        if open_index >= len(tokens) or tokens[open_index].text != "(":
            continue
        close_index = _matching_token(tokens, open_index, "(", ")")
        if close_index is None:
            continue
        after = close_index + 1
        if (
            after + 1 < len(tokens)
            and tokens[after].text == "-"
            and tokens[after + 1].text == ">"
            and _type_contains_device_model(
                tokens, after + 2, type_names, None, resolver
            )
        ):
            functions.add(name)
    return functions


def _device_model_bindings(
    tokens: list[Token],
    is_use_token: list[bool],
    type_names: set[str],
    device_model_functions: set[str],
    local_factory_types: set[str],
    resolver: TypeResolver | None = None,
) -> tuple[set[str], set[str]]:
    device_model: set[str] = set()
    safe: set[str] = set()

    def classify(name: str, type_start: int, type_end: int | None = None) -> None:
        if name in {"self", "_"}:
            return
        if _type_contains_device_model(
            tokens, type_start, type_names, type_end, resolver
        ):
            device_model.add(name)
        else:
            safe.add(name)

    for index, token in enumerate(tokens):
        if is_use_token[index] or token.text != "fn":
            continue
        if index + 1 >= len(tokens) or not _is_identifier(tokens[index + 1].text):
            continue
        open_index = index + 2
        while open_index < len(tokens) and tokens[open_index].text not in {"(", ";", "{"}:
            open_index += 1
        if open_index >= len(tokens) or tokens[open_index].text != "(":
            continue
        close_index = _matching_token(tokens, open_index, "(", ")")
        if close_index is None:
            continue
        for seg_start, seg_end in _split_top_level(tokens, open_index + 1, close_index):
            annotation = _annotation_in_segment(tokens, seg_start, seg_end)
            if annotation is not None:
                name, type_start = annotation
                classify(name, type_start, seg_end)

    for index, token in enumerate(tokens):
        if is_use_token[index] or token.text != "|":
            continue
        if index == 0 or tokens[index - 1].text not in {
            "=", "(", ",", "{", ";", "return", "move", "=>", "["
        }:
            continue
        end = index + 1
        depth = 0
        while end < len(tokens):
            text = tokens[end].text
            if text in {"(", "[", "{"}:
                depth += 1
            elif text in {")", "]", "}"}:
                if depth == 0:
                    break
                depth -= 1
            elif text in {"|", ";"} and depth == 0:
                break
            end += 1
        if end >= len(tokens) or tokens[end].text != "|":
            continue
        for seg_start, seg_end in _split_top_level(tokens, index + 1, end):
            annotation = _annotation_in_segment(tokens, seg_start, seg_end)
            if annotation is not None:
                name, type_start = annotation
                classify(name, type_start, seg_end)

    for index, token in enumerate(tokens):
        if is_use_token[index] or token.text != "let":
            continue
        cursor = index + 1
        if cursor < len(tokens) and tokens[cursor].text == "mut":
            cursor += 1
        if cursor >= len(tokens) or not _is_identifier(tokens[cursor].text):
            continue
        name = tokens[cursor].text
        cursor += 1
        if cursor < len(tokens) and tokens[cursor].text == ":":
            type_start = cursor + 1
            type_end = type_start
            depth = 0
            while type_end < len(tokens):
                text = tokens[type_end].text
                if depth == 0 and text in {"=", ";", ","}:
                    break
                if text in {"(", "[", "{", "<"}:
                    depth += 1
                elif text in {")", "]", "}", ">"}:
                    depth = max(0, depth - 1)
                type_end += 1
            classify(name, type_start, type_end)
        elif cursor < len(tokens) and tokens[cursor].text == "=":
            value_start = cursor + 1
            if _expression_contains_device_model(
                tokens,
                value_start,
                type_names,
                device_model_functions,
                device_model,
                resolver,
            ):
                device_model.add(name)
                safe.discard(name)
            else:
                leading = _leading_identifier(tokens, value_start)
                if leading in local_factory_types or leading in safe:
                    safe.add(name)
                else:
                    safe.discard(name)

    for index, token in enumerate(tokens):
        if is_use_token[index]:
            continue
        if (
            _is_identifier(token.text)
            and index + 1 < len(tokens)
            and tokens[index + 1].text == ":"
            and token.text not in {"self", "_"}
        ):
            if _type_contains_device_model(
                tokens, index + 2, type_names, None, resolver
            ):
                device_model.add(token.text)
    return device_model, safe


def _receiver_is_proven_non_device_model(
    receiver_index: int,
    tokens: list[Token],
    device_model: set[str],
    safe: set[str],
    impl_blocks: list[tuple[int, int, str | None]],
    local_factory_types: set[str],
) -> bool:
    receiver = tokens[receiver_index].text
    if receiver == "self":
        enclosing: tuple[int, str | None] | None = None
        for start, end, type_name in impl_blocks:
            if start < receiver_index < end:
                if enclosing is None or start > enclosing[0]:
                    enclosing = (start, type_name)
        return (
            enclosing is not None
            and enclosing[1] is not None
            and enclosing[1] in local_factory_types
        )
    if not _is_identifier(receiver):
        return False
    if receiver in device_model:
        return False
    return receiver in safe


def scan_rust_source(
    relative: str,
    text: str,
    reexports: ReexportIndex,
) -> list[Occurrence]:
    cleaned = strip_comments_and_strings(text)
    tokens = tokenize(cleaned)
    contexts = inline_module_contexts(tokens)
    leaves = collect_use_leaves(tokens, contexts)
    resolved, imports = _resolve_imports(relative, leaves)
    occurrences: list[Occurrence] = []

    def type_is_device_model(segments: list[str], token_index: int) -> bool:
        inline_parts = contexts[token_index] if token_index < len(contexts) else ()
        canonical = _resolve_import_segments(segments, relative, inline_parts, imports)
        return _path_is_device_model(canonical, reexports)

    is_use_token = [False] * len(tokens)

    for leaf in leaves:
        for position in range(leaf.index, min(leaf.end, len(tokens) - 1) + 1):
            is_use_token[position] = True
    for leaf, canonical in zip(leaves, resolved):
        glob = bool(leaf.segments) and leaf.segments[-1] == "*"
        classified = _classify_absolute(canonical, glob, reexports)
        if classified is not None:
            rule, target = classified
            occurrences.append(Occurrence(relative, leaf.line, rule, target))

    type_names = _device_model_type_names(
        tokens, is_use_token, imports, reexports, type_is_device_model
    )
    local_type_aliases: set[tuple[str, ...]] = set()
    for alias, _start, _end, declaration_index in _type_alias_declarations(
        tokens, is_use_token
    ):
        if alias not in type_names:
            continue
        inline_parts = (
            contexts[declaration_index]
            if declaration_index < len(contexts)
            else ()
        )
        local_type_aliases.add(tuple(resolve_path([alias], relative, inline_parts)))
    device_model_functions = _device_model_functions(
        tokens, is_use_token, type_names, type_is_device_model
    )
    local_types = _local_type_names(tokens, is_use_token)
    impl_blocks = _impl_blocks(tokens, is_use_token)
    local_factory_types = _local_factory_types(
        tokens, is_use_token, local_types, type_names
    )
    bindings, safe_bindings = _device_model_bindings(
        tokens,
        is_use_token,
        type_names,
        device_model_functions,
        local_factory_types,
        type_is_device_model,
    )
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
            canonical = resolve_path(segments, relative, contexts[index])
        classified = _classify_absolute(
            canonical, False, reexports, local_type_aliases
        )
        if (
            classified is None
            and len(segments) == 1
            and segments[0] in DRIVER_FACTORY_NAMES
            and index >= 2
            and tokens[index - 1].text == "."
            and _call_open_after(tokens, end) is not None
            and not _receiver_is_proven_non_device_model(
                index - 2,
                tokens,
                bindings,
                safe_bindings,
                impl_blocks,
                local_factory_types,
            )
        ):
            classified = ("legacy-driver", "device_registry")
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


def _source_roots(root: Path) -> list[Path]:
    files: list[Path] = []
    for relative in ("lib/src", "desktop/src", "android/src", "cli/src"):
        directory = root / relative
        if not directory.is_dir():
            continue
        for path in sorted(directory.rglob("*.rs")):
            relative_parts = path.relative_to(root).parts
            if any(part in {".git", "target", "node_modules"} for part in relative_parts):
                continue
            files.append(path)
    return files


@dataclass
class SourceAnalysis:
    pub_items: list[tuple[tuple[str, tuple[str, ...], str], list[str]]]
    glob_items: list[tuple[tuple[str, tuple[str, ...]], list[str]]]
    modules: dict[tuple[str, tuple[str, ...]], ModuleInfo]
    children: dict[tuple[str, tuple[str, ...]], set[str]]
    type_aliases: list[tuple[tuple[str, tuple[str, ...], str], list[list[str]]]]


def _pub_declared_name(tokens: list[Token], start: int) -> str | None:
    cursor = start
    qualifiers = {"async", "unsafe", "extern", "default"}
    while cursor < len(tokens) and tokens[cursor].text in qualifiers:
        cursor += 1
    if (
        cursor + 1 < len(tokens)
        and tokens[cursor].text == "const"
        and tokens[cursor + 1].text == "fn"
    ):
        cursor += 1
    if cursor >= len(tokens):
        return None
    keyword = tokens[cursor].text
    if keyword in {
        "fn",
        "struct",
        "enum",
        "trait",
        "type",
        "const",
        "static",
        "mod",
        "union",
    }:
        if cursor + 1 < len(tokens) and _is_identifier(tokens[cursor + 1].text):
            return tokens[cursor + 1].text
    return None


def _analyze_sources(root: Path) -> SourceAnalysis:
    pub_items: list[tuple[tuple[str, tuple[str, ...], str], list[str]]] = []
    glob_items: list[tuple[tuple[str, tuple[str, ...]], list[str]]] = []
    modules: dict[tuple[str, tuple[str, ...]], ModuleInfo] = {}
    children: dict[tuple[str, tuple[str, ...]], set[str]] = defaultdict(set)
    type_aliases: list[
        tuple[tuple[str, tuple[str, ...], str], list[list[str]]]
    ] = []

    def ensure_module(crate_id: str, module_tuple: tuple[str, ...]) -> None:
        key = (crate_id, module_tuple)
        if key not in modules:
            modules[key] = ModuleInfo(set(), False)
            if module_tuple:
                children[(crate_id, module_tuple[:-1])].add(module_tuple[-1])

    for path in _source_roots(root):
        relative = path.relative_to(root).as_posix()
        try:
            text = path.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError) as error:
            raise ConfigError(f"cannot read {relative}: {error}") from error
        cleaned = strip_comments_and_strings(text)
        tokens = tokenize(cleaned)
        contexts = inline_module_contexts(tokens)
        crate_id, base_list = module_context(relative)
        base = tuple(base_list)
        ensure_module(crate_id, base)
        for context in set(contexts):
            for length in range(1, len(context) + 1):
                ensure_module(crate_id, base + context[:length])
        for index, token in enumerate(tokens):
            if token.text != "pub":
                continue
            cursor = index + 1
            if cursor < len(tokens) and tokens[cursor].text == "(":
                depth = 1
                cursor += 1
                while cursor < len(tokens) and depth:
                    if tokens[cursor].text == "(":
                        depth += 1
                    elif tokens[cursor].text == ")":
                        depth -= 1
                    cursor += 1
            if cursor < len(tokens) and tokens[cursor].text == "use":
                continue
            name = _pub_declared_name(tokens, cursor)
            if name:
                module_key = (crate_id, base + contexts[index])
                ensure_module(*module_key)
                modules[module_key].names.add(name)
        leaves = collect_use_leaves(tokens, contexts)
        for leaf in leaves:
            if not leaf.is_pub:
                continue
            module_key = (crate_id, base + leaf.inline_parts)
            ensure_module(*module_key)
            if leaf.segments and leaf.segments[-1] == "*":
                modules[module_key].has_glob = True
            else:
                exported_name = leaf.alias or leaf.segments[-1]
                if exported_name:
                    modules[module_key].names.add(exported_name)
        if relative.startswith(LEGACY_REEXPORT_SKIP_PREFIXES):
            continue
        resolved, imports = _resolve_imports(relative, leaves)
        for leaf, canonical in zip(leaves, resolved):
            if not leaf.is_pub:
                continue
            module_tuple = base + leaf.inline_parts
            if leaf.segments and leaf.segments[-1] == "*":
                glob_items.append(((crate_id, module_tuple), canonical))
            else:
                exported_name = leaf.alias or leaf.segments[-1]
                if exported_name:
                    pub_items.append(
                        ((crate_id, module_tuple, exported_name), canonical)
                    )
        is_use_token = [False] * len(tokens)
        for leaf in leaves:
            for position in range(leaf.index, min(leaf.end, len(tokens) - 1) + 1):
                is_use_token[position] = True
        for index, token in enumerate(tokens):
            if is_use_token[index] or token.text != "type":
                continue
            if not _has_pub_modifier(tokens, index):
                continue
            if index + 1 >= len(tokens) or not _is_identifier(tokens[index + 1].text):
                continue
            alias = tokens[index + 1].text
            cursor = index + 2
            while cursor < len(tokens) and tokens[cursor].text not in {"=", ";"}:
                cursor += 1
            if cursor >= len(tokens) or tokens[cursor].text != "=":
                continue
            start = cursor + 1
            end = start
            depth = 0
            while end < len(tokens):
                text = tokens[end].text
                if depth == 0 and text == ";":
                    break
                if text in {"(", "[", "{", "<"}:
                    depth += 1
                elif text in {")", "]", "}", ">"}:
                    depth = max(0, depth - 1)
                end += 1
            inline_parts = contexts[index] if index < len(contexts) else ()
            paths: list[list[str]] = []
            for segments, chain_index in _type_path_chains(tokens, start, end):
                chain_inline = (
                    contexts[chain_index]
                    if chain_index < len(contexts)
                    else inline_parts
                )
                canonical = _resolve_import_segments(
                    segments, relative, chain_inline, imports
                )
                if canonical:
                    paths.append(canonical)
            if paths:
                type_aliases.append(
                    ((crate_id, base + inline_parts, alias), paths)
                )
    return SourceAnalysis(pub_items, glob_items, modules, dict(children), type_aliases)


def collect_reexports(root: Path) -> ReexportIndex:
    analysis = _analyze_sources(root)
    index = ReexportIndex({}, {}, analysis.children, {})
    named_items: list[tuple[tuple[str, tuple[str, ...], str], list[str]]] = list(
        analysis.pub_items
    )
    wildcard_items: list[tuple[tuple[str, tuple[str, ...]], list[str]]] = []
    device_model_items: list[
        tuple[tuple[str, tuple[str, ...], str], list[str]]
    ] = [(key, list(resolved)) for key, resolved in analysis.pub_items]
    for key, paths in analysis.type_aliases:
        for path in paths:
            device_model_items.append((key, list(path)))
    for module_key, target in analysis.glob_items:
        reexport_crate, reexport_module = module_key
        if target:
            target_crate = LIB_CRATE if target[0] == "openscq30_lib" else target[0]
            target_info = analysis.modules.get((target_crate, tuple(target[1:])))
        else:
            target_info = None
        if target_info is not None and not target_info.has_glob:
            for name in sorted(target_info.names):
                candidate = list(target) + [name]
                named_items.append(
                    ((reexport_crate, reexport_module, name), candidate)
                )
                device_model_items.append(
                    ((reexport_crate, reexport_module, name), list(candidate))
                )
        else:
            if target_info is not None:
                for name in sorted(target_info.names):
                    candidate = list(target) + [name]
                    device_model_items.append(
                        ((reexport_crate, reexport_module, name), list(candidate))
                    )
            wildcard_items.append((module_key, target))
    for _ in range(8):
        changed = False
        for key, resolved in named_items:
            canonical = apply_reexports(resolved, index)
            if _classify_normalized(canonical, False) is None:
                continue
            key_path = [key[0]] + list(key[1]) + [key[2]]
            if canonical[: len(key_path)] == key_path:
                continue
            if index.named.get(key) != canonical:
                index.named[key] = canonical
                changed = True
        for key, resolved in device_model_items:
            canonical = _device_model_target(resolved, index)
            if canonical is None:
                continue
            key_path = [key[0]] + list(key[1]) + [key[2]]
            if canonical[: len(key_path)] == key_path:
                continue
            if index.device_model.get(key) != canonical:
                index.device_model[key] = canonical
                changed = True
        for module_key, target in wildcard_items:
            canonical = apply_reexports(target, index, use_wildcards=False)
            if _classify_normalized(canonical, True) is None:
                continue
            targets = index.wildcards.setdefault(module_key, [])
            if canonical not in targets:
                targets.append(canonical)
                changed = True
        if not changed:
            break
    return index


def _protected_rust_files(root: Path) -> list[Path]:
    files: list[Path] = []
    for area in PROTECTED_AREAS:
        directory = root / area
        if not directory.is_dir():
            raise ConfigError(
                f"protected area is missing or renamed: {area.rstrip('/')} must exist and be scanned"
            )
        area_files: list[Path] = []
        for path in sorted(directory.rglob("*.rs")):
            relative_parts = path.relative_to(root).parts
            if any(part in {".git", "target", "node_modules"} for part in relative_parts):
                continue
            area_files.append(path)
        if not area_files:
            raise ConfigError(
                f"protected area contains no Rust sources: {area.rstrip('/')} must be scanned"
            )
        files.extend(area_files)
    return files


def _protected_manifests(root: Path) -> list[Path]:
    manifests: list[Path] = []
    for relative in PROTECTED_MANIFESTS:
        path = root / relative
        if not path.is_file():
            raise ConfigError(f"protected manifest is missing or renamed: {relative} must exist")
        manifests.append(path)
    for area in MANIFEST_CRATE_ROOTS:
        base = root / area
        if not base.is_dir():
            raise ConfigError(
                f"protected area is missing or renamed: {area} must exist and be scanned"
            )
        crate_dirs = [
            entry
            for entry in sorted(base.iterdir())
            if entry.is_dir() and entry.name not in {".git", "target", "node_modules"}
        ]
        if not crate_dirs:
            raise ConfigError(
                f"protected area contains no crate directories: {area} must contain crates with Cargo.toml"
            )
        for crate_dir in crate_dirs:
            manifest = crate_dir / "Cargo.toml"
            if not manifest.is_file():
                relative = manifest.relative_to(root).as_posix()
                raise ConfigError(
                    f"protected manifest is missing or renamed: {relative} must exist"
                )
            manifests.append(manifest)
    return sorted(set(manifests))


def collect_occurrences(
    root: Path, reexports: dict
) -> tuple[list[Occurrence], int]:
    occurrences: list[Occurrence] = []
    files = _protected_rust_files(root)
    for path in files:
        relative = path.relative_to(root).as_posix()
        try:
            text = path.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError) as error:
            raise ConfigError(f"cannot read {relative}: {error}") from error
        occurrences.extend(scan_rust_source(relative, text, reexports))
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
    reexports = collect_reexports(root)
    occurrences, checked_files = collect_occurrences(root, reexports)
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
    occurrences_by_area: dict[str, int] = {
        area.rstrip("/"): 0 for area in PROTECTED_AREAS
    }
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
        occurrences_by_area=occurrences_by_area,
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
