"""Report product metrics and enforce the final name inventory in Git trees."""

import argparse
import hashlib
import io
import json
import re
import subprocess
import sys
import zipfile
from collections import Counter
from dataclasses import dataclass
from pathlib import Path

from dedup_metrics import (
    AREAS, RAW_STRING, ROOT, AreaMetrics, count_sources, product_line_flags, require_coverage,
    skip_block_comment, skip_char_or_lifetime, skip_string,
)

NAMES = ("pilot", "openscq30")
REGISTER = "scripts/cleanup_exceptions.json"


@dataclass
class Snapshot:
    areas: dict[str, AreaMetrics]
    groups: dict[str, str]
    matches: dict[str, Counter[str]]
    outside: set[str]
    exceptions: dict
    texts: dict[str, str]

    def product_paths(self) -> set[str]:
        return {path for metrics in self.areas.values() for path in metrics.files}

    def counts(self, group=None):
        paths = {path for path in self.matches if not group or self.groups[path] == group}
        return {
            name: sum(any(name in line.lower() for line in self.matches[path]) for path in paths)
            for name in NAMES
        } | {"union": len(paths)}

    def digest(self, path):
        # Bind the exception to the exact lines, including repetitions, independent of line numbers.
        content = "\n".join(sorted(self.matches.get(path, Counter()).elements()))
        return hashlib.sha256(content.encode()).hexdigest()


def snapshot(files: dict[str, bytes]) -> Snapshot:
    sources = {area: {} for area in AREAS}
    matches = {}
    groups = {}
    outside = set()
    texts = {}
    for path, raw in files.items():
        name = Path(path)
        lines = Counter()
        if any(word in path.lower() for word in NAMES):
            lines["path: " + path] += 1
        text = ""
        if raw.startswith((b"\xff\xfe", b"\xfe\xff")):
            text = raw.decode("utf-16", errors="replace")
        elif b"\0" not in raw:
            text = raw.decode("utf-8", errors="replace")
        else:
            # A resource compiler may accept UTF-16 without a BOM. Look for
            # wide names on either byte alignment before classifying a blob.
            folded = raw.lower()
            for encoding in ("utf-16-le", "utf-16-be"):
                offsets = [folded.find(word.encode(encoding)) for word in NAMES]
                if any(index >= 0 for index in offsets):
                    start = min(index for index in offsets if index >= 0) % 2
                    text = raw[start:].decode(encoding, errors="replace")
                    break
            else:
                if any(word.encode() in folded for word in NAMES):
                    text = raw.decode("utf-8", errors="replace")
        if any(word in text.lower() for word in NAMES):
            lines.update(line for line in text.splitlines() if any(word in line.lower() for word in NAMES))
        if lines:
            matches[path] = lines
        if {"tests", "test", "androidTest"}.intersection(name.parts) or name.name.startswith("test_"):
            groups[path] = "tests"
        elif path.startswith("docs/") or ".md" in name.suffixes:
            groups[path] = "docs"
        else:
            groups[path] = "active"
        # Rust can include a source file under any extension. Keep only decoded
        # text and compare potential moves lazily when product sources change.
        if text:
            texts[path] = text
        if name.suffix in AREAS.values():
            if {"target", "node_modules"}.intersection(name.parts):
                outside.add(path)
            # The historical library metric includes build.rs. Runtime Rust is guarded in lib/src.
            if (path.startswith("lib/") and name.suffix == ".rs"
                    and not path.startswith(("lib/src/", "lib/tests/"))):
                outside.add(path)
            for area, suffix in AREAS.items():
                if path.startswith(area + "/") and name.suffix == suffix:
                    if raw and (not text or "\ufffd" in text):
                        raise ValueError(f"Invalid source encoding: {path}")
                    sources[area][name] = text
                    break
            else:
                android_test_or_build = name.suffix == ".kt" and path.startswith(
                    ("android/app/src/test/", "android/app/src/androidTest/", "android/buildSrc/src/")
                )
                client_test = name.suffix == ".rs" and path.startswith(("desktop/tests/", "cli/tests/"))
                if not (android_test_or_build or client_test):
                    outside.add(path)
    areas = require_coverage({area: count_sources(items) for area, items in sources.items()})
    for area, items in sources.items():
        for path in items:
            if path.as_posix() not in areas[area].files:
                groups[path.as_posix()] = "tests"
    return Snapshot(areas, groups, matches, outside, json.loads(files.get(REGISTER, b"{}")), texts)


TOKEN = re.compile(r"\s+|//[^\n]*|/\*|\w+|.")


def source_key(text: str) -> tuple[str, ...]:
    """Ignore formatting and comments, preserving token boundaries and quoted contents."""
    tokens = []
    start = 0
    while start < len(text):
        token = TOKEN.match(text, start)
        end = token.end()
        if token[0] == "/*":
            end = skip_block_comment(text, start)
        elif not token[0].isspace() and not token[0].startswith("//"):
            if raw := RAW_STRING.match(text, start):
                closing = '"' + raw[1]
                close = text.find(closing, raw.end())
                end = len(text) if close < 0 else close + len(closing)
            elif token[0] == '"':
                end = skip_string(text, start)
            elif token[0] == "'":
                end = skip_char_or_lifetime(text, start)
            tokens.append(text[start:end])
        start = end
    # Distinct comment-only files must not all match one another.
    return tuple(tokens) or (text,)


def violations(before: Snapshot, after: Snapshot) -> list[str]:
    errors = [f"New source outside measured areas: {path}" for path in sorted(after.outside - before.outside)]
    product = after.product_paths()
    # A moved file may leave an include! stub at its original path. Compare
    # the old body of each changed source, excluding formatting-only edits.
    removed = {}
    for path in sorted(before.product_paths()):
        previous = before.texts.get(path)
        current = after.texts.get(path) if path in product else None
        if previous and previous != current:
            key = source_key(previous)
            if not current or key != source_key(current):
                removed[key] = path
    if removed:
        for path, text in after.texts.items():
            if path in product or before.texts.get(path) == text:
                continue
            key = source_key(text)
            if key in removed and source_key(before.texts.get(path, "")) != key:
                errors.append(f"Product source moved out of coverage: {removed[key]} -> {path}")
    return errors + name_errors(after)


def name_errors(after: Snapshot) -> list[str]:
    """The base is for code coverage only. Even unchanged names require exact evidence."""
    errors = []
    for path, entry in after.exceptions.items():
        if (not all(entry.get(key) for key in ("owner", "reason", "review"))
                or path not in after.matches or entry.get("sha256") != after.digest(path)):
            errors.append(f"Invalid or stale name exception: {path}")
    product = after.product_paths()
    for path in after.matches:
        if path in product and path.endswith(".rs") and path != "lib/src/storage/android_database.rs":
            text = after.texts.get(path, "")
            if any(live and line in after.matches[path]
                   for live, line in zip(product_line_flags(text), text.splitlines())):
                errors.append(f"Retired name in product Rust: {path}")
        if any(name in path.lower() for name in NAMES):
            errors.append(f"Retired name in path: {path}")
        if path not in after.exceptions:
            errors.append(f"Unreviewed name in {path} (sha256 {after.digest(path)})")
    return errors


def inventory(current: Snapshot):
    for path in sorted(current.matches):
        entry = current.exceptions.get(path, {})
        lines = [str(n) for n, line in enumerate(current.texts.get(path, "").splitlines(), 1)
                 if any(word in line.lower() for word in NAMES)]
        print(f"{path}:{','.join(lines)} {entry.get('reason', 'unreviewed')}")


def read_tree(revision: str) -> Snapshot:
    sha = subprocess.check_output(
        ["git", "rev-parse", "--verify", "--end-of-options", revision + "^{commit}"], cwd=ROOT, text=True
    ).strip()
    print(sha)
    paths = subprocess.check_output(["git", "ls-tree", "-rz", "--name-only", sha], cwd=ROOT)
    archive = subprocess.check_output(["git", "archive", "--format=zip", "-0", sha], cwd=ROOT)
    with zipfile.ZipFile(io.BytesIO(archive)) as tree:
        files = {entry.filename: tree.read(entry) for entry in tree.infolist() if not entry.is_dir()}
        if set(files) != set(paths.decode().rstrip("\0").split("\0")):
            raise ValueError("Git archive differs from tracked paths, check export-ignore and submodules")
        return snapshot(files)


def report(current: Snapshot, base: Snapshot | None):
    total = delta = 0
    for area, data in current.areas.items():
        change = data.product_lines - base.areas[area].product_lines if base else 0
        total += data.product_lines
        delta += change
        print(f"{area}: {data.product_lines} product lines ({change:+}), "
              f"{data.product_files} product files, {data.test_files} test files")
    print(f"Total: {total} product lines ({delta:+})")
    for group in ("active", "docs", "tests", None):
        old = base.counts(group) if base else current.counts(group)
        print(group or "all", *(f"{key}={value} ({value-old[key]:+})"
                                for key, value in current.counts(group).items()))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", help="reject regressions against this Git revision")
    parser.add_argument("--revision", default="HEAD")
    parser.add_argument("--inventory", action="store_true", help="list every remaining line with its reason")
    args = parser.parse_args()
    base = read_tree(args.base) if args.base else None
    current = read_tree(args.revision)
    report(current, base)
    if args.inventory:
        inventory(current)
    errors = violations(base, current) if base else name_errors(current)
    for error in errors:
        print(error, file=sys.stderr)
    return bool(errors)


if __name__ == "__main__":
    sys.exit(main())
