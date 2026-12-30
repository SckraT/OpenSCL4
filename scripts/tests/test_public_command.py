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

# Match invocations of the former command without flagging attribution or internal crate names.
STALE_COMMAND_PATTERNS = [
    re.compile(r"--bin openscq30\b"),
    re.compile(r"target/debug/openscq30\b"),
    re.compile(r"build-output/openscq30\b"),
    re.compile(r"\bopenscq30\.1\b"),
    re.compile(r"(?<![/\w-])openscq30 (?:list-models|pilot|scenario|device|paired-devices|completions)\b"),
]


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

    def test_scenario_targets_match_both_platforms_and_the_manual(self):
        expected = {p.stem for p in (ROOT / "cli/tests").glob("scenario_*.rs")}
        self.assertEqual(19, len(expected))
        self.assertTrue((ROOT / "cli/tests/scenario_a3954/disconnect.rs").is_file())
        for path in ("test.yml", "test-windows.yml"):
            with self.subTest(workflow=path):
                content = (ROOT / ".github/workflows" / path).read_text(encoding="utf-8")
                self.assertEqual(expected, set(re.findall(r"--test (scenario_\w+)", content)))
                self.assertIn("--test command_name", content)
        manual = (ROOT / "cli/resources/manual/openscl4-cli.1").read_text(encoding="utf-8")
        self.assertIn("openscl4-cli scenario --mock-model A3954", manual)
        linux = (ROOT / ".github/workflows/test.yml").read_text(encoding="utf-8")
        artifact = "openscl4-cli-a3954-scenario-linux-x86_64"
        self.assertEqual(2, linux.count(f"name: {artifact}\n"))
        self.assertIn(f"{artifact}.tar.gz", linux)
        self.assertIn('scenario --mock-model A3954 | python3', linux)

    def test_current_scenario_examples_do_not_use_the_removed_subcommand(self):
        paths = ("docs/development.md", "cli/resources/manual/openscl4-cli.1",
                 ".github/workflows/test.yml", ".github/workflows/test-windows.yml")
        stale = re.compile(r"(?:openscl4(?:-cli)?(?:\.exe)?|openscq30-cli\s+--)\s+pilot\b|--test pilot_\w+")
        for path in paths:
            with self.subTest(path=path):
                self.assertIsNone(stale.search((ROOT / path).read_text(encoding="utf-8")))

    def test_documentation_and_scripts_do_not_run_the_former_command(self):
        offenders = []
        for path in documented_files():
            relative = path.relative_to(ROOT).as_posix()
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
        # Exercise the removed option alone and on both sides of a command.
        for arguments in ("--desktop-pilot", "--desktop-pilot list-models", "list-models --desktop-pilot"):
            self.assertIn(f'"$portable" {arguments}\n', build)
        self.assertIn("REMOVED=2", build)
        self.assertIn("PREFIX=2", build)
        self.assertIn("cmd /v:on /k", build)
        self.assertIn("VERSION=0", build)
        self.assertIn("BAD=2", build)
        self.assertIn("PRECEDENCE=2", build)
        self.assertIn("scripts/check-model-catalog.py", build)


if __name__ == "__main__":
    unittest.main()
