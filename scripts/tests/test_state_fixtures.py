"""Verify the mapping to the original, independent state captures."""

import hashlib
import json
import subprocess
import tempfile
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]


def check_state(root, record):
    body = (root / record["path"]).read_bytes()
    if len(body) != record["size"] or hashlib.sha256(body).hexdigest() != record["sha256"]:
        raise ValueError(f"State differs from the original capture: {record['path']}")


class StateCapturesTest(unittest.TestCase):
    def setUp(self):
        ledger = json.loads((ROOT / "docs/model-parity-provenance.json").read_text(encoding="utf-8"))
        self.revision = ledger["stateFiles"]["revision"]
        self.files = ledger["stateFiles"]["files"]

    def test_offline_captures_are_unique_and_unchanged(self):
        self.assertEqual(len(self.files), 20)
        for key in ("original", "path"):
            self.assertEqual(len({entry[key] for entry in self.files}), 20)
        for entry in self.files:
            with self.subTest(path=entry["path"]):
                self.assertFalse((ROOT / entry["original"]).exists())
                check_state(ROOT, entry)

    def test_substitution_with_the_same_length_fails(self):
        entry = self.files[0]
        body = (ROOT / entry["path"]).read_bytes()
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            path = root / entry["path"]
            path.parent.mkdir(parents=True)
            path.write_bytes(bytes([body[0] ^ 1]) + body[1:])
            with self.assertRaisesRegex(ValueError, "original capture"):
                check_state(root, entry)

    def test_compare_to_the_original_git_objects_when_available(self):
        if not (ROOT / ".git").exists() or subprocess.run(
            ["git", "cat-file", "-e", self.revision], cwd=ROOT, capture_output=True
        ).returncode:
            self.skipTest("original Git objects unavailable in this checkout")
        for entry in self.files:
            original = subprocess.check_output(
                ["git", "show", self.revision + ":" + entry["original"]], cwd=ROOT
            )
            self.assertEqual(original, (ROOT / entry["path"]).read_bytes(), entry["path"])
