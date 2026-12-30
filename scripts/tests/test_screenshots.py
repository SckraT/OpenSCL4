"""Verify the frozen UIA evidence inventory, including in shallow checkouts."""

import hashlib
import os
import re
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from scripts import check_screenshots


class ArchiveTest(unittest.TestCase):
    def test_inventory_in_shallow_checkout(self):
        # Pin the complete source mapping as well as the binary checksums.
        index = check_screenshots.INDEX
        rows = check_screenshots.read_index(index)
        self.assertEqual(len(rows), 2173)
        self.assertEqual(
            hashlib.sha256(index.read_bytes().replace(b"\r\n", b"\n")).hexdigest(),
            "3fdf126ccd7a13a219cdf97d28d37be30b85276299bda07657bca36db3ed3eec",
        )

    def test_reports_link_to_exact_archived_paths(self):
        root = check_screenshots.ROOT / "docs"
        rows = check_screenshots.read_index(check_screenshots.INDEX)
        base = f"https://github.com/SckraT/OpenSCL4/blob/{check_screenshots.ARCHIVE}/"
        for report, prefix, count in (
            ("model-parity-wave1.md", "docs/images/parity-wave1-", 2),
            ("evidence/446-tray-panel-acceptance.md", "docs/evidence/446-b5b2b000/", 5),
        ):
            links = re.findall(r"\]\(([^)]+\.png)\)", (root / report).read_text(encoding="utf-8"))
            self.assertEqual(len(links), count)
            self.assertEqual(set(links), {base + path for path in rows if path.startswith(prefix)})

        log = (root / "evidence/304-app-check-en-uia.txt").read_text(encoding="utf-8")
        self.assertIn("saved 304-controls-en.png", log)
        self.assertIn("docs/images/304-controls-en.png", rows)

    def test_missing_image_and_changed_bytes_are_reported_by_path(self):
        with tempfile.TemporaryDirectory() as tmp, patch.dict(os.environ):
            # Hooks export repository paths that override cwd even for git init.
            local_vars = subprocess.check_output(["git", "rev-parse", "--local-env-vars"], text=True)
            for name in local_vars.splitlines():
                os.environ.pop(name, None)
            root = Path(tmp)
            path = "docs/images/example.png"
            image = root / path
            image.parent.mkdir(parents=True)
            image.write_bytes(b"image")
            subprocess.run(["git", "init", "-q"], cwd=root, check=True)
            worktree = subprocess.check_output(["git", "rev-parse", "--show-toplevel"], cwd=root, text=True)
            self.assertEqual(root.resolve(), Path(worktree.strip()).resolve())
            subprocess.run(["git", "add", path], cwd=root, check=True)
            self.assertTrue((root / ".git" / "index").is_file())
            tree = subprocess.check_output(["git", "write-tree"], cwd=root, text=True).strip()
            expected = {path: hashlib.sha256(image.read_bytes()).hexdigest()}
            image.unlink()
            check_screenshots.verify(root, tree, expected)
            with self.assertRaisesRegex(ValueError, "missing.*absent.png"):
                check_screenshots.verify(root, tree, {**expected, "docs/images/absent.png": "f" * 64})
            with self.assertRaisesRegex(ValueError, "SHA-256.*example.png"):
                check_screenshots.verify(root, tree, {path: "f" * 64})
            with self.assertRaisesRegex(ValueError, "unlisted.*example.png"):
                check_screenshots.verify(root, tree, {})
