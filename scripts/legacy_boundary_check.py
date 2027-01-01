#!/usr/bin/env python3
"""Fail-closed architectural boundary check for the modular OpenSCL4 clients.

The previous protocol drivers, session API and monolithic desktop controller
have been retired. This check scans the modular source paths and workspace
manifests for dependencies on them. Any uncovered occurrence fails the gate.
The reviewed exception registry is scripts/legacy_boundary_allowlist.json.

What is checked automatically (source paths, not only Cargo packages)
---------------------------------------------------------------------
Protected consumer paths (Rust sources and their Cargo manifests):
  * core/crates/**           modular core (no legacy surface allowed)
  * transports/**            modular transports (no legacy surface allowed)
  * lib/src/**               shared rules, API and infrastructure
  * desktop/src/**           entire desktop client including required bindings/
  * android/src/**           Android/UniFFI adapter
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
desktop/src/bindings/app_catalog.rs):
  * legacy-session          OpenSCQ30Session and its CLI helper openscq30_session
                            (lib/src/api/session.rs)
  * legacy-device           OpenSCQ30Device / OpenSCQ30DeviceRegistry and the
                            lib/src/api/device.rs surface
  * legacy-driver           the former driver modules crate::devices/** inside
                            openscl4-lib, and the driver factory
                            device_registry / demo_device_registry
                            (lib/src/devices/**, including device_model.rs).
                            A method call to device_registry or
                            demo_device_registry is a violation by default,
                            including calls written with a turbofish
                            (method::<T>(...)).  A qualified path to either
                            name through DeviceModel or through any alias,
                            re-export or Deref wrapper of it is a violation as
                            well, including: ordinary paths
                            (DeviceModel::device_registry,
                            Model::demo_device_registry::<T>(...)), angle-
                            bracketed qualified paths
                            (<DeviceModel>::device_registry,
                            <crate::devices::DeviceModel>::device_registry,
                            <Model>::device_registry::<T>(...)), and Self in
                            an impl block whose self type is DeviceModel or an
                            alias/wrapper of it (Self::device_registry,
                            <Self>::device_registry).  Type names are resolved
                            through the file's imports, local type aliases,
                            same-file and indexed Deref<Target = DeviceModel>
                            wrappers, and cross-file pub use re-exports, pub
                            type aliases and pub Deref wrappers indexed from
                            lib/src, desktop/src, android/src and cli/src,
                            including chains of renamed re-exports and
                            transitive chains of named and glob re-exports.
                            A method call is allowed only when the receiver is
                            proven not to be DeviceModel or an alias/wrapper of
                            it: a same-file binding annotation (fn/let/closure
                            parameter or struct field) whose resolved type is
                            concrete and proven unrelated; the self receiver of
                            an impl block on a locally declared
                            struct/enum/union that defines an impl fn with that
                            name; or a let binding initialized from such a
                            local type.  A binding whose type contains an
                            active generic type parameter, dyn or impl Trait
                            is not proven safe and stays a violation; a type
                            that dereferences to DeviceModel (custom Deref
                            impl or a generic wrapper whose type carries
                            DeviceModel) counts as DeviceModel.  Every other
                            receiver - if let/match/for patterns, helper
                            results, call chains such as
                            DeviceModel::from_code("...").device_registry(...),
                            unannotated locals, unresolved helpers - is a
                            violation, not a skip.
  * legacy-connection       ConnectionBackends / RfcommBackend /
                            RfcommConnection / connection_backend
                            (lib/src/connection_backend.rs)
  * legacy-controller       the monolithic desktop controller module
                            (desktop/src/controller.rs) from desktop/src/bindings
  * legacy-android-adapter  the former Android UniFFI adapter module
                            android/src/api.rs (new_session and its surface)
  * legacy-reexport         glob imports and glob re-exports that expose
                            legacy modules or the openscl4-lib crate root
  * legacy-gui              libcosmic / the openscq30-gui package from any
                            protected crate (manifest or source)
  * legacy-package          retired helpers and former names of the renamed Rust packages
  * legacy-feature          retired legacy-protocol declaration

Allowed shared surfaces (not legacy dependencies):
  * openscl4_lib::storage (including 1.x migration helpers such as
    merge_legacy_profiles and stored_model_code)
  * DeviceModel and other public identities that outlive a driver
  * openscl4_models ModelDriver/registry and the modular core/session crates
  * openscl4_lib::client, settings, equalizer_profiles, connection descriptors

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

The archive check in scripts/check-modular-clients.sh separately rejects the
return of retired crate directories and source paths, even without imports
from the protected clients.

What remains for human review (not proven by this static check)
---------------------------------------------------------------
  * use of crate::app::{tray, tray_panel, tray_panel_host} from desktop/src/bindings
    and related configuration and presentation modules for the Slint client's
    notification area (see REVIEW_ONLY_DEPENDENCIES);
  * test oracles and fixtures outside the protected paths that capture former
    behavior;
  * comments, documentation and string literals (deliberately ignored);
  * runtime reachability through shared modules such as lib/src/storage;
  * Desktop uses the declared module hierarchy for literal #[path] attributes.
    Review cfg_attr, generated modules and #[path] outside desktop/src by hand.
    Their module depth, like that of undeclared files, follows the file layout;
  * local alias and Deref propagation stops at a fixed point. Cross-file
    indexing is bounded to 32 passes, and individual re-export and model
    target lookups to 8 rewrites each. Review longer chains manually;
  * cross-file re-export and pub type alias chains are indexed only from
    lib/src, desktop/src, android/src and cli/src; declarations in
    core/crates/**, transports/** and cli/tests/** are not indexed for alias
    resolution (protected files there are still scanned for forbidden
    imports and paths, and allowlisted only through the exception registry).
    cli/tests/** remains reachable because cli/Cargo.toml depends on
    openscl4-lib, while core/crates/** and transports/** would need a new
    Cargo dependency before such an alias could be reached;
  * Rust macro expansions are not expanded: tokens passed to a macro
    invocation are scanned as ordinary tokens, but a path synthesized inside a
    macro_rules! or an external procedural macro body is not resolved, so a
    macro that emits device_registry calls is reviewed manually;
  * Deref wrappers (impl Deref for W { type Target = DeviceModel; }) are
    resolved when declared in the same file or in an indexed source root
    (lib/src, desktop/src, android/src, cli/src).  A wrapper declared only in
    core/crates/**, transports/** or an external crate is not indexed for
    cross-file Deref resolution: an annotation naming such a wrapper looks
    like any other concrete foreign type and is not proven to dereference to
    DeviceModel, so this remains a manual-review gap.  Generic wrappers whose
    type carries DeviceModel in a type argument are caught by that argument;
    associated-type projections, DerefMut-only impls and pointer/unsafe deref
    tricks are not modelled;
  * impl blocks for DeviceModel in another scanned file are seen through the
    indexed imports, re-exports, type aliases and Deref wrappers.
    Self::device_registry and <Self>::device_registry are resolved inside the
    scanned impl block itself; dynamic dispatch or a default trait method whose
    implementation lives elsewhere is reviewed manually;
  * a receiver-side method reference or field access without a call (no
    following call parentheses), for example m.device_registry or
    m.device_registry::<T> without (...), is not treated as a method call;
    qualified paths such as DeviceModel::device_registry are still reported;
  * generated bindings, Kotlin code under android/app/ and UI files.

Usage:
    python -B scripts/legacy_boundary_check.py --check [--list-files]
Exit codes: 0 green, 1 forbidden dependency or excess occurrence, 2 malformed
configuration, invocation or missing protected coverage.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import sys
import tomllib
from collections import defaultdict
from dataclasses import dataclass
from pathlib import Path
from typing import Callable, Iterable

from check_cargo_boundaries import RETIRED_FEATURE, RETIRED_PACKAGES

ROOT = Path(__file__).resolve().parents[1]
ALLOWLIST_RELATIVE = "scripts/legacy_boundary_allowlist.json"

PROTECTED_AREAS = (
    "core/crates/",
    "transports/",
    "lib/src/",
    "desktop/src/",
    "android/src/",
    "cli/",
)

PROTECTED_MANIFESTS = (
    "Cargo.toml",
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
    "legacy-package",
    "legacy-feature",
}

TARGET_DESCRIPTIONS = {
    "OpenSCQ30Session": "legacy session lib/src/api/session.rs (OpenSCQ30Session)",
    "openscq30_session": "legacy session helper cli/src/lib.rs (openscq30_session)",
    "OpenSCQ30Device": "legacy device trait lib/src/api/device.rs (OpenSCQ30Device)",
    "OpenSCQ30DeviceRegistry": "legacy device registry lib/src/api/device.rs (OpenSCQ30DeviceRegistry)",
    "api::session": "legacy session module lib/src/api/session.rs",
    "api::*": "glob import of the legacy API module lib/src/api/** (session/device)",
    "crate::*": "glob import of the openscl4-lib crate root that re-exports legacy symbols",
    "openscl4_lib::device": "legacy device module lib/src/api/device.rs",
    "openscl4_lib::*": "glob import of the openscl4-lib crate root that re-exports legacy symbols",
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
        "consumer": "desktop/src/bindings/**",
        "target": "crate::app::{tray, tray_panel, tray_panel_host} and crate::config/presentation",
        "why_review": (
            "The Slint client uses the tray modules and the current configuration and presentation "
            "rules. Review changes to the notification-area lifecycle and settings wiring together."
        ),
    },
)

# Rust accepts Unicode and raw identifiers (for example mod r#type;).
# Preserve original offsets for attributes while indexing the canonical name.
IDENTIFIER = re.compile(r"[^\W\d]\w*")
TOKEN = re.compile(rf"::|(?:r#)?{IDENTIFIER.pattern}|[^\s\w]")

LEGACY_USE_AFTER = {None, ";", "{", "}", "pub", ")", "]"}

EXTERNAL_CRATE_PREFIXES = {"openscl4_lib", "openscq30_gui", "libcosmic"}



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
    absolute: bool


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
class ImplDetail:
    impl_index: int
    trait_start: int | None
    trait_end: int | None
    self_start: int
    self_end: int
    body_open: int
    body_close: int
    generic_parameters: tuple[str, ...]


@dataclass
class ImplState:
    detail: ImplDetail
    self_canonical: list[str] | None
    self_is_device_model: bool
    self_unproven: bool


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
    checked_paths: list[str]
    occurrences_by_area: dict[str, int]

    @property
    def checked_files(self) -> int:
        return sum(path.endswith(".rs") for path in self.checked_paths)


def load_allowlist(path: Path) -> list[dict]:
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
        text = match.group(0).removeprefix("r#")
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


@dataclass
class RustSource:
    relative: str
    text: str
    crate_id: str
    parts: tuple[str, ...]


def resolve_path(
    segments: list[str],
    source: RustSource,
    inline_parts: tuple[str, ...] = (),
) -> list[str]:
    if not segments:
        return []
    crate_id = source.crate_id
    module_parts = list(source.parts + inline_parts)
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
                    f"cannot resolve relative path {'::'.join(segments)} in {source.relative}: "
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
        lookup_crate = LIB_CRATE if crate_id == "openscl4_lib" else crate_id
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
        if segments == ["openscl4_lib"]:
            return ("legacy-reexport", "openscl4_lib::*")
        if segments == [LIB_CRATE]:
            return ("legacy-reexport", "crate::*")
        if segments[0] in {LIB_CRATE, "openscl4_lib"} and segments[1:] == ["api"]:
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
    if segments[0] in {LIB_CRATE, "openscl4_lib"} and len(segments) >= 2:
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
            return ("legacy-device", "openscl4_lib::device")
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
    local_device_model_paths: set[tuple[str, ...]] | None = None,
    device_model_names: set[str] | None = None,
) -> tuple[str, str] | None:
    if not segments:
        return None
    normalized = apply_reexports(segments, reexports)
    if len(normalized) > 1 and normalized[-1] in DRIVER_FACTORY_NAMES:
        prefix = normalized[:-1]
        if (
            _path_is_device_model(prefix, reexports)
            or (
                local_device_model_paths is not None
                and tuple(prefix) in local_device_model_paths
            )
            or (
                device_model_names is not None
                and any(segment in device_model_names for segment in prefix)
            )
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
        lookup_crate = LIB_CRATE if crate_id == "openscl4_lib" else crate_id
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
            segments.append(("::", tokens[index].line))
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
            absolute = bool(path_parts) and path_parts[0][0] == "::"
            if absolute:
                path_parts = path_parts[1:]
            segments = tuple(name for name, _ in path_parts)
            if not segments:
                continue
            line = path_parts[0][1] if path_parts else tokens[index].line
            leaves.append(
                UseLeaf(index, end, segments, line, alias, inline_parts, is_pub, absolute)
            )
    return leaves


def _resolve_import_segments(
    segments: list[str],
    source: RustSource,
    inline_parts: tuple[str, ...],
    imports: dict[str, list[str]],
) -> list[str]:
    if not segments:
        return []
    first = segments[0]
    if first in imports:
        return imports[first] + list(segments[1:])
    return resolve_path(segments, source, inline_parts)


def _resolve_imports(
    source: RustSource,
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
            if (
                not leaf.absolute and first in declared_names
                and first not in imports and first != own_name
            ):
                next_remaining.append(position)
                continue
            base_segments = segments[:-1] if glob else segments
            canonical = base_segments if leaf.absolute else _resolve_import_segments(
                base_segments, source, leaf.inline_parts, imports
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
            f"cannot resolve import aliases in {source.relative} at line(s) {lines}: "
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


def _matching_angle(tokens: list[Token], open_index: int) -> int | None:
    depth = 0
    for cursor in range(open_index, len(tokens)):
        text = tokens[cursor].text
        if text == "<":
            depth += 1
        elif text == ">":
            if cursor > open_index and tokens[cursor - 1].text == "-":
                continue
            depth -= 1
            if depth == 0:
                return cursor
        elif depth == 0 and cursor > open_index and text in {";", "{", "}"}:
            return None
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
            if text == ">" and cursor > start and tokens[cursor - 1].text == "-":
                continue
            depth = max(0, depth - 1)
        elif text == "," and depth == 0:
            segments.append((segment_start, cursor))
            segment_start = cursor + 1
    segments.append((segment_start, end))
    return segments


def _is_item_impl_position(tokens: list[Token], index: int) -> bool:
    if index == 0:
        return True
    previous = tokens[index - 1].text
    if previous in {":", "&", "<", ",", ">", "=", "(", "["}:
        return False
    if _is_identifier(previous):
        return previous in {"unsafe", "default"}
    return True


def _parse_generic_parameters(
    tokens: list[Token], open_index: int
) -> tuple[tuple[str, ...], int | None]:
    close = _matching_angle(tokens, open_index)
    if close is None:
        return (), None
    names: list[str] = []
    for segment_start, segment_end in _split_top_level(
        tokens, open_index + 1, close
    ):
        cursor = segment_start
        if (
            cursor + 1 < segment_end
            and tokens[cursor].text == "#"
            and tokens[cursor + 1].text == "["
        ):
            bracket_depth = 0
            cursor += 1
            while cursor < segment_end:
                text = tokens[cursor].text
                if text == "[":
                    bracket_depth += 1
                elif text == "]":
                    bracket_depth -= 1
                    if bracket_depth == 0:
                        cursor += 1
                        break
                cursor += 1
        if cursor >= segment_end:
            continue
        first = tokens[cursor].text
        if first == "'":
            continue
        if first == "const":
            continue
        if _is_identifier(first):
            names.append(first)
    return tuple(names), close


def _item_scope_end(tokens: list[Token], start: int) -> int:
    cursor = start
    paren_depth = 0
    bracket_depth = 0
    while cursor < len(tokens):
        text = tokens[cursor].text
        if text == "(":
            paren_depth += 1
        elif text == ")":
            paren_depth = max(0, paren_depth - 1)
        elif text == "[":
            bracket_depth += 1
        elif text == "]":
            bracket_depth = max(0, bracket_depth - 1)
        elif paren_depth == 0 and bracket_depth == 0 and text == "{":
            close = _matching_token(tokens, cursor, "{", "}")
            return close if close is not None else len(tokens) - 1
        elif paren_depth == 0 and bracket_depth == 0 and text == ";":
            return cursor
        cursor += 1
    return len(tokens) - 1


def _generic_scopes(
    tokens: list[Token], is_use_token: list[bool]
) -> list[tuple[str, int, int]]:
    scopes: list[tuple[str, int, int]] = []
    for index, token in enumerate(tokens):
        if is_use_token[index] or not _is_identifier(token.text):
            continue
        keyword = token.text
        if keyword == "fn":
            cursor = index + 1
            if cursor < len(tokens) and _is_identifier(tokens[cursor].text):
                cursor += 1
            if cursor < len(tokens) and tokens[cursor].text == "<":
                names, _close = _parse_generic_parameters(tokens, cursor)
                if names:
                    end = _item_scope_end(tokens, index)
                    for name in names:
                        scopes.append((name, index, end))
        elif keyword == "impl":
            if not _is_item_impl_position(tokens, index):
                continue
            cursor = index + 1
            if cursor < len(tokens) and tokens[cursor].text == "<":
                names, _close = _parse_generic_parameters(tokens, cursor)
                if names:
                    end = _item_scope_end(tokens, index)
                    for name in names:
                        scopes.append((name, index, end))
        elif keyword in {"struct", "enum", "union", "trait"}:
            cursor = index + 1
            if cursor < len(tokens) and _is_identifier(tokens[cursor].text):
                cursor += 1
            if cursor < len(tokens) and tokens[cursor].text == "<":
                names, _close = _parse_generic_parameters(tokens, cursor)
                if names:
                    end = _item_scope_end(tokens, index)
                    for name in names:
                        scopes.append((name, index, end))
        elif keyword == "type":
            if index > 0 and tokens[index - 1].text in {":", "::"}:
                continue
            cursor = index + 1
            if cursor < len(tokens) and _is_identifier(tokens[cursor].text):
                cursor += 1
            if cursor < len(tokens) and tokens[cursor].text == "<":
                names, _close = _parse_generic_parameters(tokens, cursor)
                if names:
                    end = _item_scope_end(tokens, index)
                    for name in names:
                        scopes.append((name, index, end))
    return scopes


def _active_generic_parameters(
    scopes: list[tuple[str, int, int]], token_index: int
) -> set[str]:
    return {
        name
        for name, start, end in scopes
        if start <= token_index <= end
    }


def _type_is_unproven(
    tokens: list[Token],
    start: int,
    end: int | None,
    token_index: int,
    generic_scopes: list[tuple[str, int, int]],
) -> bool:
    limit = len(tokens) if end is None else min(end, len(tokens))
    active = _active_generic_parameters(generic_scopes, token_index)
    depth = 0
    cursor = start
    while cursor < limit:
        text = tokens[cursor].text
        if end is None and depth == 0 and text in {",", ")", ";", "=", "{", "where", "|"}:
            break
        if text == "<":
            depth += 1
        elif text == ">":
            depth = max(0, depth - 1)
        if text in {"dyn", "impl"}:
            return True
        if (
            _is_identifier(text)
            and text in active
            and (cursor == 0 or tokens[cursor - 1].text not in {"::", "."})
        ):
            return True
        cursor += 1
    return False


def _impl_associated_type_ranges(
    tokens: list[Token],
    declarations: list[tuple[str, int, int, int]],
    body_open: int,
    body_close: int,
    name: str,
) -> list[tuple[int, int]]:
    ranges: list[tuple[int, int]] = []
    for alias, start, end, declaration_index in declarations:
        if alias != name or not (body_open < declaration_index < body_close):
            continue
        depth = 0
        for cursor in range(body_open, declaration_index):
            if tokens[cursor].text == "{":
                depth += 1
            elif tokens[cursor].text == "}":
                depth = max(0, depth - 1)
        if depth == 1:
            ranges.append((start, end))
    return ranges


def _impl_details(
    tokens: list[Token], is_use_token: list[bool]
) -> list[ImplDetail]:
    details: list[ImplDetail] = []
    for index, token in enumerate(tokens):
        if is_use_token[index] or token.text != "impl":
            continue
        if not _is_item_impl_position(tokens, index):
            continue
        cursor = index + 1
        generic_parameters: tuple[str, ...] = ()
        if cursor < len(tokens) and tokens[cursor].text == "<":
            generic_parameters, close = _parse_generic_parameters(tokens, cursor)
            if close is None:
                continue
            cursor = close + 1
        if cursor < len(tokens) and tokens[cursor].text == "!":
            cursor += 1
        declaration_start = cursor
        for_index: int | None = None
        angle_depth = 0
        paren_depth = 0
        bracket_depth = 0
        stop: int | None = None
        while cursor < len(tokens):
            text = tokens[cursor].text
            if text == "<":
                angle_depth += 1
            elif text == ">":
                if cursor > 0 and tokens[cursor - 1].text == "-":
                    cursor += 1
                    continue
                angle_depth = max(0, angle_depth - 1)
            elif text == "(":
                paren_depth += 1
            elif text == ")":
                paren_depth = max(0, paren_depth - 1)
            elif text == "[":
                bracket_depth += 1
            elif text == "]":
                bracket_depth = max(0, bracket_depth - 1)
            elif angle_depth == 0 and paren_depth == 0 and bracket_depth == 0:
                if text == "for" and for_index is None:
                    for_index = cursor
                elif text in {"where", "{", ";"}:
                    stop = cursor
                    break
            cursor += 1
        if stop is None or tokens[stop].text != "{":
            continue
        closing = _matching_token(tokens, stop, "{", "}")
        if closing is None:
            continue
        if for_index is not None:
            trait_start, trait_end = declaration_start, for_index
            self_start, self_end = for_index + 1, stop
        else:
            trait_start = None
            trait_end = None
            self_start, self_end = declaration_start, stop
        if self_start >= self_end:
            continue
        details.append(
            ImplDetail(
                impl_index=index,
                trait_start=trait_start,
                trait_end=trait_end,
                self_start=self_start,
                self_end=self_end,
                body_open=stop,
                body_close=closing,
                generic_parameters=generic_parameters,
            )
        )
    return details


TypeResolver = Callable[[list[str], int], bool]


def _after_path_separator(tokens: list[Token], index: int) -> bool:
    return index > 0 and tokens[index - 1].text == "::"


def _path_resolver(
    tokens: list[Token],
    source: RustSource,
    contexts: list[tuple[str, ...]],
    imports: dict[str, list[str]],
) -> Callable[[list[str], int], list[str]]:
    def resolve(segments: list[str], index: int) -> list[str]:
        # A leading :: names an external crate even if a local import shadows it.
        if _after_path_separator(tokens, index):
            return segments
        return _resolve_import_segments(segments, source, contexts[index], imports)

    return resolve


def _starts_path(tokens: list[Token], cursor: int, start: int) -> bool:
    """Distinguish a leading :: from the separator inside a path."""
    if cursor == start or tokens[cursor - 1].text != "::":
        return True
    if cursor == start + 1:
        return True
    if cursor >= start + 3 and tokens[cursor - 3].text == "'":
        return True  # &'a ::crate_name::Type
    before = tokens[cursor - 2].text
    return before in {"mut", "const", "dyn", "impl", "as", "return"} or (
        not _is_identifier(before) and before not in {">", ")"}
    )


def _type_path_chains(
    tokens: list[Token], start: int, end: int
) -> list[tuple[list[str], int]]:
    chains: list[tuple[list[str], int]] = []
    cursor = start
    while cursor < end:
        text = tokens[cursor].text
        if (
            _is_identifier(text)
            and text not in {"mut", "const", "dyn", "impl", "as"}
            and (cursor == start or tokens[cursor - 1].text not in {".", "'"})
            and _starts_path(tokens, cursor, start)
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


def _deref_targets(
    tokens: list[Token],
    impl_details: list[ImplDetail],
    generic_scopes: list[tuple[str, int, int]],
    type_alias_decls: list[tuple[str, int, int, int]],
    chain_canonical: Callable[[list[str], int], list[str]],
) -> Iterable[tuple[list[str], list[str], tuple[int, int]]]:
    """Use the same wrapper and Target rules in the file scan and repository index."""

    def first_chain(start: int, end: int) -> tuple[list[str], int] | None:
        chains = _type_path_chains(tokens, start, end)
        return chains[0] if chains else None

    for detail in impl_details:
        if detail.trait_start is None or detail.trait_end is None:
            continue
        trait_chain = first_chain(detail.trait_start, detail.trait_end)
        if trait_chain is None:
            continue
        trait_segments, trait_index = trait_chain
        trait_canonical = chain_canonical(trait_segments, trait_index)
        if not trait_canonical or trait_canonical[-1] not in {"Deref", "DerefMut"}:
            continue
        self_chain = first_chain(detail.self_start, detail.self_end)
        if self_chain is None:
            continue
        self_segments, self_index = self_chain
        if self_segments == ["Self"]:
            continue
        if tokens[detail.self_start].text in {"dyn", "impl"}:
            continue
        if (
            len(self_segments) == 1
            and self_segments[0]
            in _active_generic_parameters(generic_scopes, detail.impl_index)
        ):
            continue
        self_canonical = chain_canonical(self_segments, self_index)
        if not self_canonical:
            continue
        target_ranges = _impl_associated_type_ranges(
            tokens,
            type_alias_decls,
            detail.body_open,
            detail.body_close,
            "Target",
        )
        if not target_ranges:
            continue
        for target in target_ranges:
            yield self_segments, self_canonical, target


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
            if text in type_names and not _after_path_separator(tokens, cursor):
                return True
            if resolver is not None and _starts_path(tokens, cursor, start):
                segments = [text]
                probe = cursor + 1
                while (
                    probe + 1 < limit
                    and tokens[probe].text == "::"
                    and _is_identifier(tokens[probe + 1].text)
                ):
                    segments.append(tokens[probe + 1].text)
                    probe += 2
                if resolver(segments, cursor):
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
            if (
                not _after_path_separator(tokens, cursor)
                and (text in type_names or text in device_model_bindings)
            ):
                return True
            if (
                text in device_model_functions
                and cursor + 1 < len(tokens)
                and tokens[cursor + 1].text == "("
            ):
                return True
            if resolver is not None and _starts_path(tokens, cursor, start):
                segments = [text]
                probe = cursor + 1
                while (
                    probe + 1 < len(tokens)
                    and tokens[probe].text == "::"
                    and _is_identifier(tokens[probe + 1].text)
                ):
                    segments.append(tokens[probe + 1].text)
                    probe += 2
                if resolver(segments, cursor):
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
    generic_scopes: list[tuple[str, int, int]] | None = None,
) -> tuple[set[str], set[str]]:
    device_model: set[str] = set()
    safe: set[str] = set()
    scopes = generic_scopes if generic_scopes is not None else []

    def classify(name: str, type_start: int, type_end: int | None = None) -> None:
        if name in {"self", "_"}:
            return
        if _type_is_unproven(tokens, type_start, type_end, type_start, scopes):
            device_model.add(name)
        elif _type_contains_device_model(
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
    source: RustSource,
    reexports: ReexportIndex,
) -> list[Occurrence]:
    relative = source.relative
    cleaned = strip_comments_and_strings(source.text)
    tokens = tokenize(cleaned)
    contexts = inline_module_contexts(tokens)
    leaves = collect_use_leaves(tokens, contexts)
    resolved, imports = _resolve_imports(source, leaves)
    occurrences: list[Occurrence] = []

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

    impl_details = _impl_details(tokens, is_use_token)
    generic_scopes = _generic_scopes(tokens, is_use_token)
    type_alias_decls = _type_alias_declarations(tokens, is_use_token)
    type_names: set[str] = set()
    local_device_model_paths: set[tuple[str, ...]] = set()
    impl_states: list[ImplState] = []

    def enclosing_impl_state(token_index: int) -> ImplState | None:
        enclosing: ImplState | None = None
        for state in impl_states:
            detail = state.detail
            if detail.body_open < token_index < detail.body_close:
                if enclosing is None or detail.body_open > enclosing.detail.body_open:
                    enclosing = state
        return enclosing

    def canonical_is_device_model(canonical: list[str]) -> bool:
        if not canonical:
            return False
        if _path_is_device_model(canonical, reexports):
            return True
        for length in range(1, len(canonical) + 1):
            if tuple(canonical[:length]) in local_device_model_paths:
                return True
        return any(segment in type_names for segment in canonical)

    chain_canonical = _path_resolver(tokens, source, contexts, imports)

    def type_is_device_model(segments: list[str], token_index: int) -> bool:
        if not segments:
            return False
        if segments[0] == "Self":
            state = enclosing_impl_state(token_index)
            if state is None:
                return True
            if state.self_is_device_model or state.self_unproven:
                return True
            if state.self_canonical is None:
                return True
            return canonical_is_device_model(
                state.self_canonical + list(segments[1:])
            )
        canonical = chain_canonical(segments, token_index)
        if _after_path_separator(tokens, token_index):
            return _path_is_device_model(canonical, reexports)
        return canonical_is_device_model(canonical)

    type_names.add("DeviceModel")
    type_names.update(
        name for name, path in imports.items() if _path_is_device_model(path, reexports)
    )
    candidates = [
        (alias, tuple(resolve_path([alias], source, contexts[index])), (start, end))
        for alias, start, end, index in type_alias_decls
    ]
    candidates.extend(
        (segments[-1], tuple(path), target)
        for segments, path, target in _deref_targets(
            tokens, impl_details, generic_scopes, type_alias_decls, chain_canonical
        )
    )
    # Aliases and Deref wrappers can depend on one another in either order.
    # Each successful pass adds a declared name or path, so even cycles terminate.
    while True:
        changed = False
        for name, path, (start, end) in candidates:
            if name in type_names and path in local_device_model_paths:
                continue
            if _type_contains_device_model(tokens, start, type_names, end, type_is_device_model):
                type_names.add(name)
                local_device_model_paths.add(path)
                changed = True
        if not changed:
            break

    for detail in impl_details:
        chains = _type_path_chains(tokens, detail.self_start, detail.self_end)
        first_self = chains[0] if chains else None
        self_canonical: list[str] | None = None
        self_is_device_model = False
        if first_self is not None and first_self[0] != ["Self"]:
            self_canonical = chain_canonical(first_self[0], first_self[1])
            for segments, chain_index in chains:
                if segments == ["Self"]:
                    continue
                candidate = chain_canonical(segments, chain_index)
                if canonical_is_device_model(candidate):
                    self_is_device_model = True
                    break
        self_unproven = False
        if first_self is None or first_self[0] == ["Self"]:
            self_unproven = True
        else:
            segments, _chain_index = first_self
            if tokens[detail.self_start].text in {"dyn", "impl"}:
                self_unproven = True
            elif (
                len(segments) == 1
                and segments[0]
                in _active_generic_parameters(generic_scopes, detail.impl_index)
            ):
                self_unproven = True
            elif self_canonical is None:
                self_unproven = True
        impl_states.append(
            ImplState(detail, self_canonical, self_is_device_model, self_unproven)
        )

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
        generic_scopes,
    )
    index = 0
    while index < len(tokens):
        if is_use_token[index]:
            index += 1
            continue
        token = tokens[index]
        if token.text == "<":
            close = _matching_angle(tokens, index)
            if close is not None:
                tail: list[str] = []
                probe = close + 1
                while (
                    probe + 1 < len(tokens)
                    and tokens[probe].text == "::"
                    and _is_identifier(tokens[probe + 1].text)
                ):
                    tail.append(tokens[probe + 1].text)
                    probe += 2
                if tail and tail[-1] in DRIVER_FACTORY_NAMES:
                    inner_chains = _type_path_chains(tokens, index + 1, close)
                    base_is_device_model = any(
                        type_is_device_model(segments, chain_index)
                        for segments, chain_index in inner_chains
                    )
                    unproven = _type_is_unproven(
                        tokens, index + 1, close, index, generic_scopes
                    )
                    if base_is_device_model or unproven:
                        occurrences.append(
                            Occurrence(
                                relative,
                                token.line,
                                "legacy-driver",
                                "device_registry",
                            )
                        )
            index += 1
            continue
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
        classified: tuple[str, str] | None = None
        if segments[0] == "Self":
            if len(segments) > 1 and segments[-1] in DRIVER_FACTORY_NAMES:
                state = enclosing_impl_state(index)
                if state is None or state.self_is_device_model or state.self_unproven:
                    classified = ("legacy-driver", "device_registry")
                elif state.self_canonical is not None:
                    classified = _classify_absolute(
                        state.self_canonical + segments[1:],
                        False,
                        reexports,
                        local_device_model_paths,
                        type_names,
                    )
        else:
            canonical = chain_canonical(segments, index)
            classified = _classify_absolute(
                canonical,
                False,
                reexports,
                local_device_model_paths,
                None if _after_path_separator(tokens, index) else type_names,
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


def parse_manifest(relative: str, text: str) -> dict:
    try:
        return tomllib.loads(text)
    except tomllib.TOMLDecodeError as error:
        raise ConfigError(f"cannot parse {relative}: {error}") from error


def scan_manifest(relative: str, text: str) -> list[Occurrence]:
    manifest = parse_manifest(relative, text)
    packages = set()
    name = manifest.get("package", {}).get("name")
    if isinstance(name, str):
        packages.add(name)
    tables = [manifest, manifest.get("workspace", {}), *manifest.get("target", {}).values()]
    dependencies = [
        table.get(section, {})
        for table in tables
        for section in ("dependencies", "build-dependencies", "dev-dependencies")
    ]
    dependencies.extend(manifest.get("patch", {}).values())
    for table in dependencies:
        for name, spec in table.items():
            packages.add(spec.get("package", name) if isinstance(spec, dict) else name)
    forbidden = [(RETIRED_PACKAGES[name], name) for name in sorted(packages & RETIRED_PACKAGES.keys())]
    if RETIRED_FEATURE in manifest.get("features", {}):
        forbidden.append(("legacy-feature", RETIRED_FEATURE))


    occurrences = []
    for rule, name in forbidden:
        name_token = re.compile(rf"(?<![A-Za-z0-9_-]){re.escape(name)}(?![A-Za-z0-9_-])")
        line = next(
            (number for number, line in enumerate(text.splitlines(), 1)
             if name_token.search(line.split("#", 1)[0])),
            1,
        )
        occurrences.append(Occurrence(relative, line, rule, name))
    return occurrences


@dataclass
class SourceAnalysis:
    pub_items: list[tuple[tuple[str, tuple[str, ...], str], list[str]]]
    glob_items: list[tuple[tuple[str, tuple[str, ...]], list[str]]]
    modules: dict[tuple[str, tuple[str, ...]], ModuleInfo]
    children: dict[tuple[str, tuple[str, ...]], set[str]]
    type_aliases: list[tuple[tuple[str, tuple[str, ...], str], list[list[str]]]]
    deref_wrappers: list[tuple[tuple[str, tuple[str, ...], str], list[list[str]]]]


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


def _analyze_sources(sources: list[RustSource]) -> SourceAnalysis:
    pub_items: list[tuple[tuple[str, tuple[str, ...], str], list[str]]] = []
    glob_items: list[tuple[tuple[str, tuple[str, ...]], list[str]]] = []
    modules: dict[tuple[str, tuple[str, ...]], ModuleInfo] = {}
    children: dict[tuple[str, tuple[str, ...]], set[str]] = defaultdict(set)
    type_aliases: list[
        tuple[tuple[str, tuple[str, ...], str], list[list[str]]]
    ] = []
    deref_wrappers: list[
        tuple[tuple[str, tuple[str, ...], str], list[list[str]]]
    ] = []

    def ensure_module(crate_id: str, module_tuple: tuple[str, ...]) -> None:
        key = (crate_id, module_tuple)
        if key not in modules:
            modules[key] = ModuleInfo(set(), False)
            if module_tuple:
                children[(crate_id, module_tuple[:-1])].add(module_tuple[-1])

    for source in sources:
        crate_id, base = source.crate_id, source.parts
        if crate_id not in {LIB_CRATE, DESKTOP_CRATE, ANDROID_CRATE, CLI_CRATE}:
            continue
        cleaned = strip_comments_and_strings(source.text)
        tokens = tokenize(cleaned)
        contexts = inline_module_contexts(tokens)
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
        resolved, imports = _resolve_imports(source, leaves)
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

        chain_canonical = _path_resolver(tokens, source, contexts, imports)

        def canonical_paths(start: int, end: int) -> list[list[str]]:
            return [
                chain_canonical(segments, index)
                for segments, index in _type_path_chains(tokens, start, end)
            ]

        type_alias_decls = _type_alias_declarations(tokens, is_use_token)
        for alias, start, end, index in type_alias_decls:
            if _has_pub_modifier(tokens, index):
                paths = canonical_paths(start, end)
                if paths:
                    type_aliases.append(((crate_id, base + contexts[index], alias), paths))

        for _, canonical_self, (start, end) in _deref_targets(
            tokens, _impl_details(tokens, is_use_token), _generic_scopes(tokens, is_use_token),
            type_alias_decls, chain_canonical,
        ):
            if len(canonical_self) < 2:
                continue
            target_paths = canonical_paths(start, end)
            if not target_paths:
                continue
            key_crate = (
                LIB_CRATE if canonical_self[0] == "openscl4_lib" else canonical_self[0]
            )
            wrapper_key = (
                key_crate,
                tuple(canonical_self[1:-1]),
                canonical_self[-1],
            )
            deref_wrappers.append((wrapper_key, target_paths))
    return SourceAnalysis(
        pub_items, glob_items, modules, dict(children), type_aliases, deref_wrappers
    )


def collect_reexports(sources: list[RustSource]) -> ReexportIndex:
    analysis = _analyze_sources(sources)
    index = ReexportIndex({}, {}, analysis.children, {})
    effective_names: dict[tuple[str, tuple[str, ...]], set[str]] = {
        key: set(info.names) for key, info in analysis.modules.items()
    }
    named_items: list[tuple[tuple[str, tuple[str, ...], str], list[str]]] = list(
        analysis.pub_items
    )
    device_model_items: list[
        tuple[tuple[str, tuple[str, ...], str], list[str]]
    ] = [(key, list(resolved)) for key, resolved in analysis.pub_items]
    for key, paths in analysis.type_aliases:
        for path in paths:
            device_model_items.append((key, list(path)))
    for key, paths in analysis.deref_wrappers:
        for path in paths:
            device_model_items.append((key, list(path)))
    known_named: set[
        tuple[tuple[str, tuple[str, ...], str], tuple[str, ...]]
    ] = {(key, tuple(candidate)) for key, candidate in named_items}
    known_device: set[
        tuple[tuple[str, tuple[str, ...], str], tuple[str, ...]]
    ] = {(key, tuple(candidate)) for key, candidate in device_model_items}
    glob_targets: list[tuple[tuple[str, tuple[str, ...]], list[str]]] = [
        (module_key, list(target))
        for module_key, target in analysis.glob_items
        if target
    ]
    for _ in range(32):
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
        for module_key, target in glob_targets:
            canonical_target = apply_reexports(target, index, use_wildcards=False)
            if not canonical_target:
                continue
            target_crate = (
                LIB_CRATE if canonical_target[0] == "openscl4_lib" else canonical_target[0]
            )
            target_key = (target_crate, tuple(canonical_target[1:]))
            target_names = effective_names.get(target_key)
            if target_names:
                current_names = effective_names.setdefault(module_key, set())
                if not target_names.issubset(current_names):
                    current_names.update(target_names)
                    changed = True
                for name in sorted(target_names):
                    candidate = list(canonical_target) + [name]
                    named_key = (module_key[0], module_key[1], name)
                    named_pair = (named_key, tuple(candidate))
                    if named_pair not in known_named:
                        known_named.add(named_pair)
                        named_items.append((named_key, list(candidate)))
                        changed = True
                    device_pair = (named_key, tuple(candidate))
                    if device_pair not in known_device:
                        known_device.add(device_pair)
                        device_model_items.append((named_key, list(candidate)))
                        changed = True
            target_info = analysis.modules.get(target_key)
            if target_info is None or target_info.has_glob:
                if _classify_normalized(canonical_target, True) is not None:
                    targets = index.wildcards.setdefault(module_key, [])
                    if canonical_target not in targets:
                        targets.append(canonical_target)
                        changed = True
            for nested in index.wildcards.get(target_key, []):
                targets = index.wildcards.setdefault(module_key, [])
                if nested not in targets:
                    targets.append(nested)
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
    try:
        workspace = parse_manifest("Cargo.toml", (root / "Cargo.toml").read_text(encoding="utf-8")).get("workspace", {})
    except (OSError, UnicodeDecodeError) as error:
        raise ConfigError(f"cannot read Cargo.toml: {error}") from error
    excluded = {path for pattern in workspace.get("exclude", []) for path in root.glob(pattern)}
    for pattern in workspace.get("members", []):
        for directory in root.glob(pattern):
            manifest = directory / "Cargo.toml"
            if directory not in excluded and manifest.is_file():
                manifests.append(manifest)
    return sorted(set(manifests))


PATH_ATTRIBUTE = re.compile(
    r"#\s*\[\s*(?:r#)?path\s*=(?P<value>\s*)\]\s*"
    r"(?:#\s*\[[^]]*\]\s*)*(?:pub\b(?:\s*\([^)]*\))?\s*)?"
)


def _module_declarations(source: RustSource):
    """Yield the enclosing modules, name, delimiter and optional literal path."""
    cleaned = strip_comments_and_strings(source.text)
    if "mod" not in cleaned:
        return
    # Match only real attributes and recover their literal from the original offsets.
    attributes = {}
    for match in PATH_ATTRIBUTE.finditer(cleaned):
        start, end = match.span("value")
        value = re.fullmatch(r'(?:r#*)?"([^"]+)"#*', source.text[start:end].strip())
        if not value:
            raise ConfigError(f"unsupported module path in {source.relative}")
        attributes[match.end()] = value[1]

    tokens = tokenize(cleaned)
    contexts = inline_module_contexts(tokens)
    for index, token in enumerate(tokens):
        if token.text == "mod" and index + 2 < len(tokens):
            name, kind = tokens[index + 1].text, tokens[index + 2].text
            if kind in {";", "{"} and _is_identifier(name):
                yield contexts[index], name, kind, attributes.pop(token.start, None)
    if attributes:
        raise ConfigError(f"unresolved module path in {source.relative}: {next(iter(attributes.values()))}")


def _desktop_modules(sources: list[RustSource]) -> None:
    """Resolve literal module paths before indexing exports or scanning consumers."""
    files = {Path(s.relative): s for s in sources if s.crate_id == DESKTOP_CRATE}
    if not any(path.is_relative_to("desktop/src/bindings") for path in files):
        raise ConfigError("desktop/src/bindings is missing or contains no Rust sources")
    visited: set[Path] = set()

    def visit(path: Path, parts: tuple[str, ...], by_path: bool) -> None:
        source = files[path]
        if path in visited:
            if source.parts != parts:
                raise ConfigError(f"ambiguous or cyclic Desktop module path: {source.relative}")
            return
        visited.add(path)
        source.parts = parts
        # A file loaded with #[path] looks up its children like mod.rs.
        use_parent = by_path or path.name in {"lib.rs", "main.rs", "mod.rs"}
        directories = {(): path.parent if use_parent else path.with_suffix("")}
        for context, name, kind, explicit in _module_declarations(source):
            child = context + (name,)
            directory = directories[context]
            if explicit:
                base = directory if context else path.parent
                target = Path(os.path.normpath(base / explicit))
            else:
                target = directory / name
            if kind == "{":
                directories[child] = target
                continue
            if not explicit:
                target = next(
                    (p for p in (target.with_suffix(".rs"), target / "mod.rs") if p in files),
                    None,
                )
                if target is None:
                    continue
            if target not in files:
                raise ConfigError(f"unscanned module path in {source.relative}: {explicit}")
            visit(target, parts + child, explicit is not None)

    # Start at the crate roots. Keep scanning undeclared files as well.
    for path in sorted(files, key=lambda p: len(files[p].parts)):
        if path not in visited:
            visit(path, files[path].parts, False)


def _read_sources(root: Path) -> list[RustSource]:
    sources = []
    for path in _protected_rust_files(root):
        relative = path.relative_to(root).as_posix()
        try:
            text = path.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError) as error:
            raise ConfigError(f"cannot read {relative}: {error}") from error
        crate, parts = module_context(relative)
        sources.append(RustSource(relative, text, crate, tuple(parts)))
    _desktop_modules(sources)
    return sources


def collect_occurrences(root: Path) -> tuple[list[Occurrence], list[str]]:
    occurrences: list[Occurrence] = []
    checked_paths = []
    sources = _read_sources(root)
    reexports = collect_reexports(sources)
    for source in sources:
        occurrences.extend(scan_rust_source(source, reexports))
        checked_paths.append(source.relative)
    for path in _protected_manifests(root):
        relative = path.relative_to(root).as_posix()
        try:
            text = path.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError) as error:
            raise ConfigError(f"cannot read {relative}: {error}") from error
        occurrences.extend(scan_manifest(relative, text))
        checked_paths.append(relative)
    return occurrences, sorted(checked_paths)


def check(root: Path, allowlist_path: Path | None = None) -> CheckResult:
    root = Path(root)
    if allowlist_path is None:
        allowlist_path = root / ALLOWLIST_RELATIVE
    exceptions = load_allowlist(Path(allowlist_path))
    allowances = {(entry["path"], entry["rule"], entry["target"]): entry for entry in exceptions}
    occurrences, checked_paths = collect_occurrences(root)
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
        checked_paths=checked_paths,
        occurrences_by_area=occurrences_by_area,
    )


def main(argv: Iterable[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Check modular client paths against new legacy dependencies."
    )
    parser.add_argument("--check", action="store_true", help="fail on any uncovered legacy dependency")
    parser.add_argument("--list-files", action="store_true", help="list checked sources and manifests on stdout")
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
    if args.list_files:
        print(*result.checked_paths, sep="\n")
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
    report = sys.stderr if args.list_files else sys.stdout
    print(
        f"legacy boundary check passed: {result.checked_files} protected source files, "
        f"{result.exception_count} exceptions covering {result.allowed_occurrences} allowed "
        f"legacy reference(s)",
        file=report,
    )
    summary = ", ".join(
        f"{area}: {count}" for area, count in sorted(result.occurrences_by_area.items())
    )
    print(f"allowed legacy references by protected area: {summary}", file=report)
    if result.unused:
        names = ", ".join(
            f"{entry['path']} -> {entry['rule']}/{entry['target']}" for entry in result.unused
        )
        print(f"unused allowlist entries may be pruned in a reviewed change: {names}", file=report)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
