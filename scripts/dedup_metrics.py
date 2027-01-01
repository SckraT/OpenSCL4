"""Count the product lines and files the dedup baseline records.

The dedup plan measures progress with three numbers: product lines, file count and the largest product
file. This script measures eight areas by default. It is the source of the
numbers in `docs/dedup-baseline.md`; use --classic on the original revision to reproduce them.

A product line is a physical line of a product source file, so blank lines and comments inside product
code count as well. Test code is counted separately and never appears in the product totals:

- a file under a `tests/` directory is an integration test and is excluded entirely;
- a `mod name;` declared under `#[cfg(test)]` is a test module, and its whole file is excluded;
- an item decorated with a bare `#[cfg(test)]` is excluded with every line it spans, including the
  attribute line. Conditional attributes such as `#[cfg(any(target_os = "linux", test))]` are product
  code on the platform that names them, so only the bare test attribute is treated as test-only.

The current report includes both clients, the CLI and transports. Kotlin is restricted to main.
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from dataclasses import dataclass, field
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]

AREAS = {
    "core/crates": ".rs",
    "lib": ".rs",
    "desktop/src": ".rs",
    "desktop/ui": ".slint",
    "android/src": ".rs",
    "android/app/src/main": ".kt",
    "cli/src": ".rs",
    "transports": ".rs",
}
CLASSIC = {key: AREAS[key] for key in ("core/crates", "lib", "desktop/ui")}
# Historical snapshot only. The current report counts bindings inside desktop/src.
CLASSIC["desktop/src/pilot"] = ".rs"

THRESHOLD = 1500

CFG_TEST_LINE = re.compile(r"^#\[cfg\(test\)\]\s*(.*)$")
MOD_DECL = re.compile(r"^(?:pub(?:\([^)]*\))?\s+)?mod\s+([A-Za-z_][A-Za-z0-9_]*)\s*;")
ATTRIBUTE = re.compile(r"\s*#\[")
RAW_STRING = re.compile(r'(?<![A-Za-z0-9_])(?:br|r)(#*)"')


@dataclass
class AreaMetrics:
    """One area's counts and its product files with their line counts."""

    source_files: int
    product_files: int
    test_files: int
    product_lines: int
    physical_lines: int
    files: dict[str, int] = field(default_factory=dict)

    def largest(self, limit: int) -> list[tuple[str, int]]:
        ordered = sorted(self.files.items(), key=lambda item: (-item[1], item[0]))
        return ordered[:limit]


def skip_block_comment(text: str, index: int) -> int:
    """Skip a (possibly nested) `/* ... */` comment and return the index just after it."""
    depth = 1
    cursor = index + 2
    while cursor < len(text):
        if text.startswith("/*", cursor):
            depth += 1
            cursor += 2
        elif text.startswith("*/", cursor):
            depth -= 1
            cursor += 2
            if depth == 0:
                return cursor
        else:
            cursor += 1
    return cursor


def skip_string(text: str, index: int) -> int:
    """Skip a `"`-opened string and return the index just after it."""
    cursor = index + 1
    while cursor < len(text):
        char = text[cursor]
        if char == "\\":
            cursor += 2
            continue
        cursor += 1
        if char == '"':
            break
    return cursor


def skip_char_or_lifetime(text: str, index: int) -> int:
    """Skip a character literal, or only the quote of a lifetime."""
    if index + 1 < len(text) and text[index + 1] == "\\":
        cursor = index + 2
        while cursor < len(text):
            char = text[cursor]
            if char == "\\":
                cursor += 2
                continue
            cursor += 1
            if char == "'":
                break
        return cursor
    if index + 2 < len(text) and text[index + 2] == "'":
        return index + 3
    return index + 1


def skip_attributes(text: str, index: int) -> int:
    """Skip whitespace and further `#[...]` attributes after a `#[cfg(test)]` line."""
    cursor = index
    while True:
        while cursor < len(text) and text[cursor].isspace():
            cursor += 1
        match = ATTRIBUTE.match(text, cursor)
        if not match:
            return cursor
        depth = 0
        cursor = match.end() - 1
        while cursor < len(text):
            char = text[cursor]
            if char == "[":
                depth += 1
            elif char == "]":
                depth -= 1
                if depth == 0:
                    cursor += 1
                    break
            cursor += 1


def item_end(text: str, start: int) -> int:
    """Return the index of the last character of the item starting at `start`."""
    depth = 0
    started = False
    cursor = start
    while cursor < len(text):
        char = text[cursor]
        if text.startswith("//", cursor):
            newline = text.find("\n", cursor)
            cursor = len(text) if newline < 0 else newline
            continue
        if text.startswith("/*", cursor):
            cursor = skip_block_comment(text, cursor)
            continue
        raw = RAW_STRING.match(text, cursor)
        if raw:
            closing = '"' + raw.group(1)
            end = text.find(closing, raw.end())
            cursor = len(text) if end < 0 else end + len(closing)
            continue
        if char == '"':
            cursor = skip_string(text, cursor)
            continue
        if char == "'":
            cursor = skip_char_or_lifetime(text, cursor)
            continue
        if char == "{":
            depth += 1
            started = True
        elif char == "}":
            depth -= 1
            if started and depth == 0:
                return cursor
        elif char == ";" and not started:
            return cursor
        cursor += 1
    return len(text) - 1


def product_line_flags(text: str) -> list[bool]:
    """Return one flag per physical line: whether the line belongs to product code."""
    lines = text.splitlines()
    flags = [True] * len(lines)
    line_starts = [0]
    for index, char in enumerate(text):
        if char == "\n":
            line_starts.append(index + 1)

    def line_index(offset: int) -> int:
        low, high = 0, len(line_starts) - 1
        while low < high:
            middle = (low + high + 1) // 2
            if line_starts[middle] <= offset:
                low = middle
            else:
                high = middle - 1
        return low

    cursor = 0
    while cursor < len(text):
        newline = text.find("\n", cursor)
        line_end = len(text) if newline < 0 else newline
        match = CFG_TEST_LINE.match(text[cursor:line_end].strip())
        if not match:
            cursor = line_end + 1
            continue
        start_line = line_index(cursor)
        remainder = match.group(1).strip()
        if remainder:
            item_start = cursor + text[cursor:line_end].index(remainder)
        else:
            item_start = skip_attributes(text, line_end + 1)
        end = item_end(text, item_start)
        end_line = line_index(end)
        for index in range(start_line, end_line + 1):
            flags[index] = False
        cursor = end + 1
    return flags


def product_line_count(path: Path) -> int:
    """Count the product lines of one source file."""
    return sum(product_line_flags(path.read_text(encoding="utf-8", errors="replace")))


def module_candidates(path: Path, name: str) -> list[Path]:
    """Return the files a `mod name;` declaration can resolve to."""
    parent = path.parent
    roots = [parent] if path.name in ("mod.rs", "lib.rs") else [parent / path.stem]
    candidates = [root / f"{name}.rs" for root in roots]
    candidates.extend(root / name / "mod.rs" for root in roots)
    return candidates


def test_module_files(files: dict[Path, str]) -> set[Path]:
    """Return files declared as `mod name;` under `#[cfg(test)]` from another file."""
    excluded: set[Path] = set()
    for path, text in files.items():
        if "#[cfg(test)]" not in text:
            continue
        lines = text.splitlines()
        for index, line in enumerate(lines):
            if line.strip() != "#[cfg(test)]":
                continue
            cursor = index + 1
            while cursor < len(lines) and (
                not lines[cursor].strip() or lines[cursor].strip().startswith("#[")
            ):
                cursor += 1
            if cursor >= len(lines):
                continue
            match = MOD_DECL.match(lines[cursor].strip())
            if not match:
                continue
            for candidate in module_candidates(path, match.group(1)):
                if candidate in files:
                    excluded.add(candidate)
    return excluded


def area_metrics(root: Path, area: str, suffixes: tuple[str, ...]) -> AreaMetrics:
    """Measure one area of the source tree."""
    return count_sources({
        path.relative_to(root): path.read_text(encoding="utf-8", errors="replace")
        for path in sorted((root / area).rglob("*")) if path.is_file() and path.suffix in suffixes
    })


def count_sources(files: dict[Path, str]) -> AreaMetrics:
    tests = {path for path in files if "tests" in path.parts[:-1]}
    tests.update(test_module_files(files))
    physical_lines = 0
    product: dict[str, int] = {}
    for path, text in files.items():
        physical_lines += len(text.splitlines())
        if path in tests:
            continue
        lines = sum(product_line_flags(text))
        if lines == 0:
            # A file whose every line is test-gated is a test file too.
            tests.add(path)
            continue
        product[path.as_posix()] = lines
    return AreaMetrics(
        source_files=len(files),
        product_files=len(product),
        test_files=len(tests),
        product_lines=sum(product.values()),
        physical_lines=physical_lines,
        files=product,
    )


def require_coverage(report: dict[str, AreaMetrics]) -> dict[str, AreaMetrics]:
    for name, metrics in report.items():
        if not metrics.product_files:
            raise ValueError(f"No product sources found in {name}")
    return report


def measure(root: Path = ROOT, *, classic: bool = False) -> dict[str, AreaMetrics]:
    """Measure every area of the baseline."""
    report = require_coverage({
        name: area_metrics(root, name, (suffix,))
        for name, suffix in (CLASSIC if classic else AREAS).items()
    })
    if not classic and not any(
        path.startswith("desktop/src/bindings/") for path in report["desktop/src"].files
    ):
        raise ValueError("No product sources found in desktop/src/bindings")
    return report


def header() -> str:
    return (
        f"{'area':<20} {'source':>7} {'product':>8} {'test':>6} "
        f"{'product lines':>14} {'physical lines':>15}"
    )


def row(name: str, metrics: AreaMetrics) -> str:
    return (
        f"{name:<20} {metrics.source_files:>7} {metrics.product_files:>8} "
        f"{metrics.test_files:>6} {metrics.product_lines:>14} {metrics.physical_lines:>15}"
    )


def print_report(report: dict[str, AreaMetrics], top: int, over: int, all_files: bool) -> None:
    print(header())
    for name, metrics in report.items():
        print(row(name, metrics))
    totals = AreaMetrics(
        source_files=sum(metrics.source_files for metrics in report.values()),
        product_files=sum(metrics.product_files for metrics in report.values()),
        test_files=sum(metrics.test_files for metrics in report.values()),
        product_lines=sum(metrics.product_lines for metrics in report.values()),
        physical_lines=sum(metrics.physical_lines for metrics in report.values()),
    )
    print(row("total", totals))
    print()
    print(f"Largest product files (top {top} per area):")
    for name, metrics in report.items():
        print(f"  {name}: " + ", ".join(f"{path} ({lines})" for path, lines in metrics.largest(top)))
    print()
    print(f"Product files above {over} lines:")
    for name, metrics in report.items():
        for path, lines in metrics.largest(len(metrics.files)):
            if lines > over:
                print(f"  {name}: {path} ({lines})")
    if all_files:
        print()
        print("Every product file:")
        for name, metrics in report.items():
            print(f"  {name}:")
            for path, lines in metrics.largest(len(metrics.files)):
                print(f"    {path}: {lines}")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=ROOT, help="source tree to measure")
    parser.add_argument("--classic", action="store_true", help="use the original four areas")
    parser.add_argument("--json", action="store_true", help="also print the report as JSON")
    parser.add_argument("--top", type=int, default=3, help="largest files listed per area")
    parser.add_argument(
        "--over", type=int, default=THRESHOLD, help="list product files above this line count"
    )
    parser.add_argument("--all-files", action="store_true", help="print every product file")
    args = parser.parse_args()
    try:
        report = measure(args.root.resolve(), classic=args.classic)
    except ValueError as error:
        parser.error(str(error))
    print_report(report, args.top, args.over, args.all_files)
    if args.json:
        print(
            json.dumps(
                {
                    name: {
                        "source_files": metrics.source_files,
                        "product_files": metrics.product_files,
                        "test_files": metrics.test_files,
                        "product_lines": metrics.product_lines,
                        "physical_lines": metrics.physical_lines,
                        "files": metrics.files,
                    }
                    for name, metrics in report.items()
                },
                indent=2,
                ensure_ascii=False,
            )
        )
    return 0


if __name__ == "__main__":
    sys.exit(main())
