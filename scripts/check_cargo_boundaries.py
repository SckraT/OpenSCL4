#!/usr/bin/env python3
"""Check resolved Cargo dependencies of the current OpenSCL4 clients."""

import argparse
import re
import subprocess
import sys
import tempfile
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
CLIENT_ROOTS = ("openscq30-lib", "openscq30-cli", "openscq30-desktop", "openscq30-android")
RETIRED_FEATURE = "legacy-protocol"
RETIRED_PACKAGES = {
    "libcosmic": "legacy-gui",
    "openscq30-gui": "legacy-gui",
    "openscq30-lib-has": "legacy-package",
    "openscq30-lib-macros": "legacy-package",
}
HEADLESS_FORBIDDEN = re.compile(r"^(slint|i-slint|libcosmic|iced|winit)([-_]|$)")


def graph_violations(root, package, target):
    command = [
        "cargo", "tree", "--locked", "--color", "never", "--prefix", "none",
        "--format", "{p}\t{f}", "--all-features", "--target", target, "-p", package,
    ]
    tree = subprocess.run(command, cwd=root, stdout=subprocess.PIPE, text=True, check=True).stdout
    dependencies = set()
    violations = set()
    for line in tree.splitlines():
        if not line.strip():
            continue
        package_id, _, features = line.partition("\t")
        name = package_id.split(maxsplit=1)[0]
        dependencies.add(name)
        if name in RETIRED_PACKAGES:
            violations.add(f"{package}: retired Cargo dependency {name}")
        if package == "openscq30-cli" and HEADLESS_FORBIDDEN.match(name):
            violations.add(f"{package}: graphical dependency {name} in the headless CLI")
        if RETIRED_FEATURE in features.removesuffix(" (*)").split(","):
            violations.add(f"{package}: {name} enabled retired Cargo feature {RETIRED_FEATURE}")
    if package not in dependencies:
        raise ValueError(f"Cargo tree did not contain its root {package}")
    return sorted(violations)


def probe_retired_dependency(target):
    # Cargo must resolve an actual dependency edge to the retired package name,
    # even with a different name at the use site. Only the identity matters here.
    with tempfile.TemporaryDirectory(prefix="openscl4-cargo-probe-") as temporary:
        root = Path(temporary)
        for directory in (root, root / "lib-has"):
            (directory / "src").mkdir(parents=True)
            (directory / "src/lib.rs").touch()
        (root / "lib-has/Cargo.toml").write_text(
            '[package]\nname = "openscq30-lib-has"\nversion = "0.0.0"\n', encoding="utf-8"
        )
        manifest = root / "Cargo.toml"
        manifest.write_text(
            '[workspace]\n[package]\nname = "openscq30-lib"\nversion = "0.0.0"\nedition = "2024"\n',
            encoding="utf-8",
        )
        subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=root, check=True)
        if graph_violations(root, "openscq30-lib", target):
            raise ValueError("The unmodified Cargo probe must pass")
        with manifest.open("a", encoding="utf-8") as file:
            file.write('[dependencies]\nrestored = { package = "openscq30-lib-has", path = "lib-has" }\n')
        subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=root, check=True)
        violations = graph_violations(root, "openscq30-lib", target)
        expected = "openscq30-lib: retired Cargo dependency openscq30-lib-has"
        if violations != [expected]:
            raise ValueError(f"Cargo dependency probe expected {expected!r}, got {violations!r}")
        print(f"Negative Cargo probe detected {expected}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("package", nargs="?", choices=CLIENT_ROOTS, help="check one client root")
    parser.add_argument("--target", help="Cargo target (default: all targets for the full check, host for one root)")
    args = parser.parse_args()
    packages = (args.package,) if args.package else CLIENT_ROOTS
    target = args.target or ("host-tuple" if args.package else "all")
    try:
        # Cargo unifies features across selected packages. Resolve each root separately.
        for package in packages:
            violations = graph_violations(ROOT, package, target)
            if violations:
                print("\n".join(violations), file=sys.stderr)
                return 1
            print(f"Cargo graph passed: {package} ({target})")
        if not args.package:
            probe_retired_dependency(target)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        print(f"Cargo boundary check failed: {error}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
