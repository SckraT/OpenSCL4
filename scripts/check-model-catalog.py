"""Compare a `list-models --json` catalog with the supported-device table in README.md.

The README table is generated from the same catalog, so a package whose catalog differs from the checked-in table
does not match the documented device list. The Linux package check and the Windows release check run this against
the program they just unpacked.
"""

import argparse
import json
import re
import sys
from collections import Counter
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]

NON_PUBLIC_MODELS = frozenset({"SoundcoreDevelopment"})


def duplicate_models(models: list[str]) -> list[str]:
    counts = Counter(models)
    return sorted(model for model, count in counts.items() if count > 1)


def public_models(models: list[str]) -> list[str]:
    return [model for model in models if model not in NON_PUBLIC_MODELS]


def readme_models() -> list[str]:
    readme = (ROOT / "README.md").read_text(encoding="utf-8")
    section = readme.split("## Supported devices", 1)[1].split("\n## ", 1)[0]
    codes = re.findall(r"(?m)^\|\s*([A-Z]\d[A-Z0-9]*)\s*\|", section)
    return ["Soundcore" + code for code in codes]


def catalog_models(catalog: Path) -> list[str]:
    models = json.loads(catalog.read_text(encoding="utf-8"))
    return [model["model"] for model in models]


def compare_models(listed: list[str], documented: list[str]) -> list[str]:
    errors = []
    catalog_duplicates = duplicate_models(listed)
    if catalog_duplicates:
        errors.append(f"duplicate model codes in the catalog: {catalog_duplicates}")
    readme_duplicates = duplicate_models(documented)
    if readme_duplicates:
        errors.append(f"duplicate model codes in README.md: {readme_duplicates}")
    listed_public = set(public_models(listed))
    documented_set = set(documented)
    missing = sorted(documented_set - listed_public)
    unexpected = sorted(listed_public - documented_set)
    if missing or unexpected:
        errors.append(
            f"the catalog differs from README.md: "
            f"missing={missing} unexpected={unexpected}"
        )
    return errors


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("catalog", type=Path, help="the file `list-models --json` wrote")
    args = parser.parse_args()
    documented = readme_models()
    listed = catalog_models(args.catalog)
    errors = compare_models(listed, documented)
    if errors:
        print("\n".join(errors), file=sys.stderr)
        return 1
    public = public_models(listed)
    print(f"{len(public)} public models match README.md")
    return 0


if __name__ == "__main__":
    sys.exit(main())
