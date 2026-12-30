#!/usr/bin/env python3
"""Check resolved Cargo dependencies of the current OpenSCL4 clients."""

import argparse
import re
import subprocess
import sys
import tempfile
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
CLIENT_ROOTS = ("openscl4-lib", "openscl4-cli", "openscl4-desktop", "openscl4-android")
RETIRED_FEATURE = "legacy-protocol"
RETIRED_PACKAGES = {
    "libcosmic": "legacy-gui",
    "openscq30-gui": "legacy-gui",
    "openscq30-lib-has": "legacy-package",
    "openscq30-lib-macros": "legacy-package",
    "openscq30-lib": "legacy-package",
    "openscq30-cli": "legacy-package",
    "openscq30-desktop": "legacy-package",
    "openscq30-android": "legacy-package",
    "openscq30-i18n": "legacy-package",
    "openscq30-i18n-macros": "legacy-package",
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
        if package == "openscl4-cli" and HEADLESS_FORBIDDEN.search(name):
            violations.add(f"{package}: graphical dependency {name} in the headless CLI")
        if RETIRED_FEATURE in features.removesuffix(" (*)").split(","):
            violations.add(f"{package}: {name} enabled retired Cargo feature {RETIRED_FEATURE}")
    if package not in dependencies:
        raise ValueError(f"Cargo tree did not contain its root {package}")
    return sorted(violations)


def probe_forbidden_dependencies(target):
    # Aliases must not hide an obsolete helper, a pre-rename package or a graphical backend.
    packages = {
        "lib-has": "openscq30-lib-has",
        "shared": "openscq30-lib",
        "backend": "vendor-Slint-backend",
    }
    consumer = "openscl4-cli"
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
            "openscl4-cli: graphical dependency vendor-Slint-backend in the headless CLI",
            "openscl4-cli: retired Cargo dependency openscq30-lib",
            "openscl4-cli: retired Cargo dependency openscq30-lib-has",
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
