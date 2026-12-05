"""The public `openscl4` command is the one name for the desktop window and the command line.

These checks keep the agreed name in the documentation and tooling that describe or run it: the README generator
and templates, the manual page and its installer, and the CI steps that build the headless command line.
"""

import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]


class PublicCommandTest(unittest.TestCase):
    def test_readme_generator_runs_the_public_command(self):
        generator = (ROOT / "scripts/generate-readme").read_text(encoding="utf-8")
        self.assertIn("cargo run --bin openscl4 -- list-models --json", generator)

    def test_readme_templates_document_the_command_line(self):
        for name in ("README.md.in", "README.ru.md.in"):
            with self.subTest(template=name):
                template = (ROOT / name).read_text(encoding="utf-8")
                self.assertIn("openscl4 list-models", template)
                self.assertIn("openscl4 --help", template)

    def test_manual_page_and_installer_use_the_public_command(self):
        manual = ROOT / "cli/resources/manual/openscl4.1"
        self.assertTrue(manual.is_file(), "the manual page is named after the public command")
        self.assertNotIn("openscq30", manual.read_text(encoding="utf-8"))
        installer = (ROOT / "cli/scripts/install.sh").read_text(encoding="utf-8")
        self.assertIn("openscl4.1", installer)
        self.assertIn("bin/openscl4", installer)
        remover = (ROOT / "cli/scripts/uninstall.sh").read_text(encoding="utf-8")
        self.assertIn("bin/openscl4", remover)

    def test_ci_builds_the_headless_command_line_under_its_own_name(self):
        windows = (ROOT / ".github/workflows/test-windows.yml").read_text(encoding="utf-8")
        self.assertIn("cargo test --locked -p openscq30-cli --lib", windows)
        self.assertNotIn("--bin openscq30", windows)
        linux = (ROOT / ".github/workflows/test.yml").read_text(encoding="utf-8")
        self.assertIn("--bin openscl4-cli", linux)
        self.assertNotIn("target/debug/openscq30", linux)
        lint = (ROOT / ".github/workflows/lint.yml").read_text(encoding="utf-8")
        self.assertIn("cargo clippy --locked -p openscq30-cli --all-targets", lint)
        self.assertNotIn("--bin openscq30", lint)


if __name__ == "__main__":
    unittest.main()
