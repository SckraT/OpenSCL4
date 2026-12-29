"""Verify the frozen UIA index against the original Git tree without checking it out."""

import csv
import hashlib
import re
import subprocess
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
ARCHIVE = "c21232befddb64b595785837c6a867d760cdddca"
INDEX = ROOT / "docs/evidence/screenshots.csv"


def read_index(index):
    hashes = {}
    with index.open(encoding="utf-8", newline="") as stream:
        for row in csv.DictReader(stream):
            path = row["path"]
            if path in hashes:
                raise ValueError(f"duplicate path {path}")
            if row["basis"] not in {"recorded", "inferred"} or not re.fullmatch(
                r"[0-9a-f]{40}", row["run_revision"]
            ):
                raise ValueError(f"invalid run revision or basis for {path}")
            if not re.fullmatch(r"[0-9a-f]{64}", row["sha256"]):
                raise ValueError(f"invalid SHA-256 for {path}")
            hashes[path] = row["sha256"]
    return hashes


def verify(root, revision, expected):
    tree = subprocess.check_output(
        ["git", "ls-tree", "-r", revision, "--", "docs/images", "docs/evidence/446-b5b2b000"],
        cwd=root,
        text=True,
    )
    blobs = {}
    for line in tree.splitlines():
        metadata, path = line.split("\t", 1)
        if path.endswith(".png") and not path.startswith("docs/images/openscl4-"):
            blobs[path] = metadata.split()[2]
    if missing := expected.keys() - blobs.keys():
        raise ValueError(f"missing image {min(missing)}")
    if extra := blobs.keys() - expected.keys():
        raise ValueError(f"unlisted image {min(extra)}")

    # One Git process, one image at a time, even when the working tree has no PNGs.
    with subprocess.Popen(
        ["git", "cat-file", "--batch"],
        cwd=root,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
    ) as git:
        for path, oid in blobs.items():
            git.stdin.write(f"{oid}\n".encode())
            git.stdin.flush()
            header = git.stdout.readline().split()
            if len(header) != 3 or header[:2] != [oid.encode(), b"blob"]:
                raise ValueError(f"missing blob for {path}")
            image = git.stdout.read(int(header[2]))
            if git.stdout.read(1) != b"\n" or hashlib.sha256(image).hexdigest() != expected[path]:
                raise ValueError(f"SHA-256 mismatch for {path}")
        git.stdin.close()
        if git.wait():
            raise RuntimeError("git cat-file failed")


if __name__ == "__main__":
    hashes = read_index(INDEX)
    verify(ROOT, ARCHIVE, hashes)
    print(f"Verified {len(hashes)} screenshots at {ARCHIVE}")
