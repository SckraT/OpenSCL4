"""Compare a `list-models --json` catalog with the supported-device table in README.md.

The README table is generated from the same catalog, so a package whose catalog differs from the checked-in table
does not match the documented device list. The Linux package check and the Windows release check run this against
the program they just unpacked.
"""

import argparse
import json
import re
import sys
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]


def readme_models() -> set[str]:
    readme = (ROOT / "README.md").read_text(encoding="utf-8")
    section = readme.split("## Supported devices", 1)[1].split("\n## ", 1)[0]
    codes = re.findall(r"(?m)^\|\s*([A-Z]\d[A-Z0-9]*)\s*\|", section)
    return {"Soundcore" + code for code in codes}


def catalog_models(catalog: Path) -> set[str]:
    models = json.loads(catalog.read_text(encoding="utf-8"))
    return {
        model["model"]
        for model in models
        if model["model"] != "SoundcoreDevelopment"
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("catalog", type=Path, help="the file `list-models --json` wrote")
    args = parser.parse_args()
    documented = readme_models()
    listed = catalog_models(args.catalog)
    if listed != documented:
        print(
            f"the catalog differs from README.md: "
            f"missing={sorted(documented - listed)} unexpected={sorted(listed - documented)}",
            file=sys.stderr,
        )
        return 1
    print(f"{len(listed)} public models match README.md")
    return 0


if __name__ == "__main__":
    sys.exit(main())
