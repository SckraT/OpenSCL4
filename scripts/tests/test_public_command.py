"""The public `openscl4` command is the one name for the desktop window and the command line.

These checks keep the agreed names in the documentation and tooling that describe or run them: the README
generator and templates, the manual page and its installer, the CI steps that build the headless command line, and
the places that still name the command from before it moved to `openscl4`.
"""

import re
import subprocess
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]

# Executable uses of the former command name. Prose about the inherited OpenSCQ30 project, internal crate names and
# the preserved upstream changelog do not match these.
STALE_COMMAND_PATTERNS = [
    re.compile(r"--bin openscq30\b"),
    re.compile(r"target/debug/openscq30\b"),
    re.compile(r"build-output/openscq30\b"),
    re.compile(r"\bopenscq30\.1\b"),
    re.compile(r"(?<![/\w-])openscq30 (?:list-models|pilot|device|paired-devices|completions)\b"),
]
# The inherited release notes preserve the upstream command name as a historical record.
STALE_COMMAND_EXEMPT = {"docs/history/upstream-changelog.md"}


def documented_files() -> list[Path]:
    paths = [ROOT / "README.md", ROOT / "README.ru.md"]
    # Every checked-in documentation page and data snapshot, including docs/history and docs/*.json.
    paths += list((ROOT / "docs").rglob("*.md"))
    paths += list((ROOT / "docs").rglob("*.json"))
    paths += list((ROOT / ".agents/skills").glob("*/SKILL.md"))
    paths += list((ROOT / ".github/workflows").glob("*.yml"))
    paths += list((ROOT / "scripts").glob("*"))
    paths += [ROOT / "cli/scripts/install.sh", ROOT / "cli/scripts/uninstall.sh", ROOT / "justfile"]
    return [path for path in paths if path.is_file()]


class PublicCommandTest(unittest.TestCase):
    def test_readme_generator_runs_the_headless_command(self):
        generator = (ROOT / "scripts/generate-readme").read_text(encoding="utf-8")
        self.assertIn(
            "cargo run -q --locked -p openscq30-cli --bin openscl4-cli -- list-models --json",
            generator,
        )
        # The generator must not build the Slint client just for the catalog.
        self.assertNotIn("--bin openscl4 ", generator)

    def test_readme_templates_document_the_command_line(self):
        for name in ("README.md.in", "README.ru.md.in"):
            with self.subTest(template=name):
                template = (ROOT / name).read_text(encoding="utf-8")
                self.assertIn("openscl4 list-models", template)
                self.assertIn("openscl4 --help", template)

    def test_manual_page_and_installer_use_the_headless_command(self):
        manual = ROOT / "cli/resources/manual/openscl4-cli.1"
        self.assertTrue(manual.is_file(), "the manual page is named after the headless command")
        text = manual.read_text(encoding="utf-8")
        self.assertIn("openscl4-cli", text)
        self.assertNotIn("openscq30", text)
        installer = (ROOT / "cli/scripts/install.sh").read_text(encoding="utf-8")
        self.assertIn("openscl4-cli.1", installer)
        self.assertIn("bin/openscl4-cli", installer)
        remover = (ROOT / "cli/scripts/uninstall.sh").read_text(encoding="utf-8")
        self.assertIn("bin/openscl4-cli", remover)
        justfile = (ROOT / "justfile").read_text(encoding="utf-8")
        self.assertIn("build-output/openscl4-cli", justfile)

    def test_ci_builds_the_headless_command_line_under_its_own_name(self):
        windows = (ROOT / ".github/workflows/test-windows.yml").read_text(encoding="utf-8")
        self.assertIn("cargo test --locked -p openscq30-cli --lib", windows)
        self.assertNotIn("--bin openscq30", windows)
        linux = (ROOT / ".github/workflows/test.yml").read_text(encoding="utf-8")
        self.assertIn("--bin openscl4-cli", linux)
        self.assertNotIn("target/debug/openscq30", linux)
        self.assertIn("target/debug/openscl4-cli", linux)
        lint = (ROOT / ".github/workflows/lint.yml").read_text(encoding="utf-8")
        self.assertIn("cargo clippy --locked -p openscq30-cli --all-targets", lint)
        self.assertNotIn("--bin openscq30", lint)

    def test_documentation_and_scripts_do_not_run_the_former_command(self):
        offenders = []
        for path in documented_files():
            relative = path.relative_to(ROOT).as_posix()
            if relative in STALE_COMMAND_EXEMPT:
                continue
            text = path.read_text(encoding="utf-8")
            for pattern in STALE_COMMAND_PATTERNS:
                for match in pattern.finditer(text):
                    line = text.count("\n", 0, match.start()) + 1
                    offenders.append(f"{relative}:{line}: {match.group(0)}")
        self.assertEqual([], offenders, "Update these uses of the former command name")

    def test_ci_checks_the_windows_console_output_and_exit_codes(self):
        build = (ROOT / ".github/workflows/build.yml").read_text(encoding="utf-8")
        self.assertIn(
            "cargo test --locked -p openscq30-desktop --test windows_console", build
        )
        # The packaged release program is what the console test runs in CI.
        self.assertIn("OPENSCL4_TEST_BINARY", build)
        # Interactive cmd must keep the exit code of a successful command and of rejected arguments, including
        # `list-models --desktop-pilot`, which stays a command-line error.
        self.assertIn("cmd /v:on /k", build)
        self.assertIn("VERSION=0", build)
        self.assertIn("BAD=2", build)
        self.assertIn("PRECEDENCE=2", build)
        self.assertIn("scripts/check-model-catalog.py", build)


if __name__ == "__main__":
    unittest.main()
