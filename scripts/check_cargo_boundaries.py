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
HEADLESS_FORBIDDEN = re.compile(r"slint|^(libcosmic|iced|winit)([-_]|$)", re.IGNORECASE)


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
        if package == "openscq30-cli" and HEADLESS_FORBIDDEN.search(name):
            violations.add(f"{package}: graphical dependency {name} in the headless CLI")
        if RETIRED_FEATURE in features.removesuffix(" (*)").split(","):
            violations.add(f"{package}: {name} enabled retired Cargo feature {RETIRED_FEATURE}")
    if package not in dependencies:
        raise ValueError(f"Cargo tree did not contain its root {package}")
    return sorted(violations)


def probe_forbidden_dependencies(target):
    # Cargo must resolve both edges under their real package names. The local
    # aliases and the absence of a graphical prefix must not hide either edge.
    packages = {"lib-has": "openscq30-lib-has", "backend": "vendor-Slint-backend"}
    consumer = "openscq30-cli"
    with tempfile.TemporaryDirectory(prefix="openscl4-cargo-probe-") as temporary:
        root = Path(temporary)
        pin = ROOT / "rust-toolchain.toml"
        (root / pin.name).write_bytes(pin.read_bytes())
        (root / "src").mkdir()
        (root / "src/lib.rs").touch()
        manifest = root / "Cargo.toml"
        manifest.write_text(
            f'[workspace]\n[package]\nname = "{consumer}"\nversion = "0.0.0"\nedition = "2024"\n',
            encoding="utf-8",
        )
        subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=root, check=True)
        if graph_violations(root, consumer, target):
            raise ValueError("The unmodified Cargo probe must pass")
        with manifest.open("a", encoding="utf-8") as file:
            file.write("[dependencies]\n")
            for directory, package in packages.items():
                (root / directory / "src").mkdir(parents=True)
                (root / directory / "src/lib.rs").touch()
                (root / directory / "Cargo.toml").write_text(
                    f'[package]\nname = "{package}"\nversion = "0.0.0"\n', encoding="utf-8"
                )
                file.write(f'{directory} = {{ package = "{package}", path = "{directory}" }}\n')
        subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=root, check=True)
        violations = graph_violations(root, consumer, target)
        expected = [
            "openscq30-cli: graphical dependency vendor-Slint-backend in the headless CLI",
            "openscq30-cli: retired Cargo dependency openscq30-lib-has",
        ]
        if violations != expected:
            raise ValueError(f"Cargo dependency probe expected {expected!r}, got {violations!r}")
        for violation in violations:
            print(f"Negative Cargo probe detected {violation}")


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
            probe_forbidden_dependencies(target)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        print(f"Cargo boundary check failed: {error}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
