import json
import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
HELPER = ROOT / "scripts" / "uia-postconditions.ps1"
SCENARIO = ROOT / "scripts" / "pilot-app-check.ps1"
PWSH = shutil.which("pwsh")


def ps_quote(value):
    """A single-quoted PowerShell literal."""
    return "'" + str(value).replace("'", "''") + "'"


def ps_strings(values):
    return "@(" + ", ".join(ps_quote(value) for value in values) + ")"


def rx(text):
    return re.escape(text)


PAGE = (
    "Text name='Equalizer bands: 8'\n"
    "Text name='Equalizer profiles'\n"
    "Text name='Save the current sound to come back to it later.'\n"
)
OTHER = "Button name='304 road'\nButton name='More for \u201c304 road\u201d'\n"
TARGET = "Button name='304 alt'\nButton name='More for \u201c304 alt\u201d'\n"
DIALOG = (
    "Text name='Delete equalizer profile?'\n"
    "Text name='Are you sure you want to delete \u201c304 alt\u201d?'\n"
    "Button name='Close'\n"
    "Button name='Cancel'\n"
    "Button name='Delete'\n"
)
TITLE_PATTERN = rx("Text name='Delete equalizer profile?'")
PAGE_PATTERN = rx("Text name='Equalizer bands")
PANEL_PATTERN = rx("Text name='Equalizer profiles'")
OTHER_PATTERNS = [rx("name='304 road'"), rx("name='More for \u201c304 road\u201d'")]
TARGET_PATTERNS = [rx("name='304 alt'"), rx("name='More for \u201c304 alt\u201d'")]
REQUIRED = [PAGE_PATTERN, PANEL_PATTERN] + OTHER_PATTERNS
BOTTOM = "Button name='Open file'\n"
BOTTOM_PATTERN = rx("Button name='Open file'")


class PowerShellHelperTestCase(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        if PWSH is None:
            raise unittest.SkipTest("PowerShell (pwsh) is required for the UIA helper tests")
        if not HELPER.is_file():
            raise AssertionError(f"{HELPER} is missing")

    def run_ps(self, body):
        """Run one isolated PowerShell case that dot-sources the helper and prints one JSON object."""
        preamble = [
            "$ErrorActionPreference = 'Stop'",
            "[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)",
            "$OutputEncoding = [System.Text.UTF8Encoding]::new($false)",
            f". {ps_quote(HELPER)}",
        ]
        script = "\n".join(preamble + [body.strip()]) + "\n"
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "case.ps1"
            path.write_text(script, encoding="utf-8")
            completed = subprocess.run(
                [PWSH, "-NoProfile", "-NonInteractive", "-File", str(path)],
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                timeout=90,
            )
        if completed.returncode != 0:
            self.fail(
                "PowerShell case failed with exit code "
                f"{completed.returncode}\nSTDOUT:\n{completed.stdout}\nSTDERR:\n{completed.stderr}"
            )
        output = completed.stdout.strip()
        if not output:
            self.fail(f"PowerShell case printed nothing\nSTDERR:\n{completed.stderr}")
        try:
            return json.loads(output.splitlines()[-1])
        except json.JSONDecodeError as error:
            self.fail(f"PowerShell case did not print JSON: {error}\nSTDOUT:\n{completed.stdout}")


class WaitTreeConfirmedTests(PowerShellHelperTestCase):
    def test_confirms_only_after_the_whole_condition_is_observed(self):
        result = self.run_ps(
            f"""
$script:reads = {ps_strings([DIALOG + PAGE, DIALOG + PAGE, PAGE])}
$script:index = 0
$reader = {{
    $i = [Math]::Min($script:index, $script:reads.Count - 1)
    [void]$script:index++
    return $script:reads[$i]
}}
$wait = Wait-Tree-Confirmed -Condition {{
    param($tree)
    ($tree -notmatch {ps_quote(TITLE_PATTERN)}) -and ($tree -match {ps_quote(PAGE_PATTERN)})
}} -TimeoutSeconds 3 -PollMilliseconds 10 -ReadTree $reader
[pscustomobject]@{{
    Confirmed = $wait.Confirmed
    Tree = $wait.Tree
    Reads = $script:index
    Error = $wait.Error
}} | ConvertTo-Json -Compress
"""
        )
        self.assertTrue(result["Confirmed"])
        self.assertEqual(3, result["Reads"])
        self.assertIn("Equalizer bands: 8", result["Tree"])
        self.assertEqual("", result["Error"])

    def test_a_dialog_that_stays_open_is_never_confirmed(self):
        result = self.run_ps(
            f"""
$reader = {{ return {ps_quote(DIALOG + PAGE)} }}
$wait = Wait-Tree-Confirmed -Condition {{
    param($tree)
    ($tree -notmatch {ps_quote(TITLE_PATTERN)}) -and ($tree -match {ps_quote(PAGE_PATTERN)})
}} -TimeoutSeconds 0 -ReadTree $reader
[pscustomobject]@{{
    Confirmed = $wait.Confirmed
    HasDialog = ($wait.Tree -match {ps_quote(TITLE_PATTERN)})
}} | ConvertTo-Json -Compress
"""
        )
        self.assertFalse(result["Confirmed"])
        self.assertTrue(result["HasDialog"])

    def test_empty_and_unreadable_trees_are_never_confirmed(self):
        result = self.run_ps(
            """
$empty = Wait-Tree-Confirmed -Condition { param($tree) $true } -TimeoutSeconds 0 -ReadTree { return '' }
$blank = Wait-Tree-Confirmed -Condition { param($tree) $true } -TimeoutSeconds 0 -ReadTree { return "   `n" }
$throwing = Wait-Tree-Confirmed -Condition { param($tree) $true } -TimeoutSeconds 0 -ReadTree { throw 'window gone' }
[pscustomobject]@{
    Empty = $empty.Confirmed
    EmptyError = $empty.Error
    Blank = $blank.Confirmed
    Throwing = $throwing.Confirmed
    ThrowingError = $throwing.Error
} | ConvertTo-Json -Compress
"""
        )
        self.assertFalse(result["Empty"])
        self.assertIn("empty", result["EmptyError"])
        self.assertFalse(result["Blank"])
        self.assertFalse(result["Throwing"])
        self.assertIn("window gone", result["ThrowingError"])


class ReadFullPageTreeTests(PowerShellHelperTestCase):
    def scan_script(self, trees, top_pattern="", bottom_pattern="", max_notches=10, stable_reads=2, throws_at=-1):
        return f"""
$script:reads = {ps_strings(trees)}
$script:index = 0
$script:scrolls = 0
$script:throwsAt = {throws_at}
$reader = {{
    $i = [Math]::Min($script:index, $script:reads.Count - 1)
    [void]$script:index++
    if ($i -eq $script:throwsAt) {{ throw 'window gone' }}
    return $script:reads[$i]
}}
$scan = Read-FullPageTree -ReadTree $reader -ScrollTop {{ $script:scrolls = $script:scrolls + 100 }} -ScrollDown {{ $script:scrolls = $script:scrolls + 1 }} -TopPattern {ps_quote(top_pattern)} -BottomPattern {ps_quote(bottom_pattern)} -MaxNotches {max_notches} -StableReads {stable_reads}
[pscustomobject]@{{
    Complete = $scan.Complete
    Tree = $scan.Tree
    Steps = $scan.Steps
    Error = $scan.Error
}} | ConvertTo-Json -Compress
"""

    def test_scan_accumulates_every_scroll_step_and_completes_at_a_stable_bottom(self):
        top = PAGE + OTHER
        middle = PAGE + OTHER + TARGET
        bottom = PAGE + OTHER + BOTTOM
        result = self.run_ps(self.scan_script([top, middle, bottom, bottom, bottom], top_pattern=PAGE_PATTERN, bottom_pattern=BOTTOM_PATTERN))
        self.assertTrue(result["Complete"])
        self.assertEqual("", result["Error"])
        self.assertGreaterEqual(result["Steps"], 5)
        self.assertIn("Equalizer bands: 8", result["Tree"])
        self.assertIn("More for \u201c304 alt\u201d", result["Tree"])
        self.assertIn("Open file", result["Tree"])

    def test_record_only_below_the_fold_is_found_by_the_full_page_scan(self):
        top = PAGE + OTHER
        middle = PAGE + OTHER + TARGET
        bottom = PAGE + OTHER + BOTTOM
        result = self.run_ps(
            self.scan_script([top, middle, bottom, bottom, bottom], top_pattern=PAGE_PATTERN, bottom_pattern=BOTTOM_PATTERN)
            + f"""
$fromTop = Test-DeletionPostcondition -Tree {ps_quote(top)} -DialogPattern {ps_quote(TITLE_PATTERN)} -RequiredPatterns {ps_strings(REQUIRED)} -AbsentPatterns {ps_strings(TARGET_PATTERNS)}
$fromScan = Test-DeletionPostcondition -Tree $scan.Tree -DialogPattern {ps_quote(TITLE_PATTERN)} -RequiredPatterns {ps_strings(REQUIRED)} -AbsentPatterns {ps_strings(TARGET_PATTERNS)}
# The helper's own pipeline result is what the scenario asserts; JSON is written after both probes.
[pscustomobject]@{{
    Complete = $scan.Complete
    ViewportOnlyPassed = $fromTop.Passed
    FullPagePassed = $fromScan.Passed
    Remaining = @($fromScan.Remaining).Count
}} | ConvertTo-Json -Compress
"""
        )
        # This is the false positive the old single-viewport check produced: the top tree has no record.
        self.assertTrue(result["ViewportOnlyPassed"])
        # The full-page scan includes the lower snapshot, so it cannot report the record as deleted.
        self.assertTrue(result["Complete"])
        self.assertFalse(result["FullPagePassed"])
        self.assertGreater(result["Remaining"], 0)

    def test_noop_scroll_cannot_prove_the_bottom_of_a_long_page(self):
        # The record is below the viewport; the bottom marker is only there too. A no-op wheel keeps returning the
        # top tree, which alone satisfies the postcondition because it contains the page, panel and other record.
        top = PAGE + OTHER
        result = self.run_ps(
            f"""
$reader = {{ return {ps_quote(top)} }}
$script:scrolls = 0
$scan = Read-FullPageTree -ReadTree $reader -ScrollTop {{ }} -ScrollDown {{ $script:scrolls = $script:scrolls + 1 }} -TopPattern {ps_quote(PAGE_PATTERN)} -BottomPattern {ps_quote(BOTTOM_PATTERN)} -MaxNotches 4 -StableReads 2
$post = Test-DeletionPostcondition -Tree $scan.Tree -DialogPattern {ps_quote(TITLE_PATTERN)} -RequiredPatterns {ps_strings(REQUIRED)} -AbsentPatterns {ps_strings(TARGET_PATTERNS)}
[pscustomobject]@{{
    Complete = $scan.Complete
    Error = $scan.Error
    PostPassed = $post.Passed
    Pipeline = ($scan.Complete -and $post.Passed)
    Scrolls = $script:scrolls
}} | ConvertTo-Json -Compress
"""
        )
        # The viewport-only predicate still passes, exactly as the old check did.
        self.assertTrue(result["PostPassed"])
        # The confirmed postcondition adds Complete and it is false: no bottom marker was observed.
        self.assertFalse(result["Complete"])
        self.assertFalse(result["Pipeline"])
        self.assertIn("bottom", result["Error"])
        self.assertEqual(4, result["Scrolls"])

    def test_a_short_page_with_its_bottom_marker_is_not_broken_by_noop_scroll(self):
        short = PAGE + OTHER + BOTTOM
        result = self.run_ps(
            f"""
$reader = {{ return {ps_quote(short)} }}
$scan = Read-FullPageTree -ReadTree $reader -ScrollTop {{ }} -ScrollDown {{ }} -TopPattern {ps_quote(PAGE_PATTERN)} -BottomPattern {ps_quote(BOTTOM_PATTERN)} -MaxNotches 4 -StableReads 2
$post = Test-DeletionPostcondition -Tree $scan.Tree -DialogPattern {ps_quote(TITLE_PATTERN)} -RequiredPatterns {ps_strings(REQUIRED)} -AbsentPatterns {ps_strings(TARGET_PATTERNS)}
[pscustomobject]@{{
    Complete = $scan.Complete
    Error = $scan.Error
    PostPassed = $post.Passed
    Pipeline = ($scan.Complete -and $post.Passed)
}} | ConvertTo-Json -Compress
"""
        )
        self.assertTrue(result["Complete"])
        self.assertEqual("", result["Error"])
        self.assertTrue(result["PostPassed"])
        self.assertTrue(result["Pipeline"])

    def test_preset_header_alone_cannot_confirm_an_empty_list(self):
        for title, create, empty in [
            ("One preset. Your settings.", "Create preset", "Your sound, in one preset"),
            ("Один пресет. Ваши настройки.", "Создать пресет", "Ваш звук — в одном пресете"),
        ]:
            with self.subTest(title=title):
                top = f"Text name='{title}'"
                button = f"Button name='{create}'"
                marker = f"Text name='{empty}'"
                for tree, expected in [(f"{top}\n{button}", False), (f"{top}\n{marker}\n{button}", True)]:
                    result = self.run_ps(self.scan_script([tree], top_pattern=rx(top), bottom_pattern=rx(marker)))
                    self.assertIs(result["Complete"], expected, tree)

    def test_incomplete_scans_are_not_successes(self):
        never = ps_quote("NEVER_A_BOTTOM_MARKER")
        result = self.run_ps(
            f"""
$empty = Read-FullPageTree -ReadTree {{ return '' }} -ScrollTop {{ }} -ScrollDown {{ }} -BottomPattern {never} -MaxNotches 3 -StableReads 2
$script:reads = {ps_strings([PAGE + OTHER, TARGET])}
$script:index = 0
$script:throwsAt = 1
$reader = {{
    $i = [Math]::Min($script:index, $script:reads.Count - 1)
    [void]$script:index++
    if ($i -eq $script:throwsAt) {{ throw 'window gone' }}
    return $script:reads[$i]
}}
$throwing = Read-FullPageTree -ReadTree $reader -ScrollTop {{ }} -ScrollDown {{ }} -BottomPattern {never} -MaxNotches 3 -StableReads 2
$script:reads = {ps_strings([PAGE + OTHER, PAGE + OTHER + TARGET, PAGE + OTHER, PAGE + OTHER + TARGET, PAGE + OTHER])}
$script:index = 0
$reader2 = {{
    $i = [Math]::Min($script:index, $script:reads.Count - 1)
    [void]$script:index++
    return $script:reads[$i]
}}
$limit = Read-FullPageTree -ReadTree $reader2 -ScrollTop {{ }} -ScrollDown {{ }} -BottomPattern {never} -MaxNotches 3 -StableReads 2
[pscustomobject]@{{
    EmptyComplete = $empty.Complete
    EmptyError = $empty.Error
    ThrowingComplete = $throwing.Complete
    ThrowingError = $throwing.Error
    LimitComplete = $limit.Complete
    LimitError = $limit.Error
}} | ConvertTo-Json -Compress
"""
        )
        self.assertFalse(result["EmptyComplete"])
        self.assertIn("empty", result["EmptyError"])
        self.assertFalse(result["ThrowingComplete"])
        self.assertIn("window gone", result["ThrowingError"])
        self.assertFalse(result["LimitComplete"])
        self.assertIn("notch limit", result["LimitError"])


class DeletionPostconditionTests(PowerShellHelperTestCase):
    def test_all_required_patterns_and_absence_confirmed_together(self):
        result = self.run_ps(
            f"""
$post = Test-DeletionPostcondition -Tree {ps_quote(PAGE + OTHER)} -DialogPattern {ps_quote(TITLE_PATTERN)} -RequiredPatterns {ps_strings(REQUIRED)} -AbsentPatterns {ps_strings(TARGET_PATTERNS)}
[pscustomobject]@{{
    Passed = $post.Passed
    HasTree = $post.HasTree
    DialogOpen = $post.DialogOpen
    Missing = @($post.Missing).Count
    Remaining = @($post.Remaining).Count
}} | ConvertTo-Json -Compress
"""
        )
        self.assertTrue(result["Passed"])
        self.assertTrue(result["HasTree"])
        self.assertFalse(result["DialogOpen"])
        self.assertEqual(0, result["Missing"])
        self.assertEqual(0, result["Remaining"])

    def test_negative_cases(self):
        cases = {
            "dialog_open": (
                DIALOG + PAGE + OTHER,
                False,
                True,
                0,
                0,
            ),
            "not_deleted": (
                PAGE + OTHER + TARGET,
                False,
                False,
                0,
                2,
            ),
            "another_page": (
                "Text name='Overview'\nButton name='Open'\n",
                False,
                False,
                4,
                0,
            ),
            "missing_panel_or_empty_state": (
                "Text name='Equalizer bands: 8'\n",
                False,
                False,
                3,
                0,
            ),
            "empty_tree": (
                "",
                False,
                False,
                4,
                0,
            ),
        }
        body = []
        for name, (tree, *_expected) in cases.items():
            body.append(
                f"""
$post = Test-DeletionPostcondition -Tree {ps_quote(tree)} -DialogPattern {ps_quote(TITLE_PATTERN)} -RequiredPatterns {ps_strings(REQUIRED)} -AbsentPatterns {ps_strings(TARGET_PATTERNS)}
$result['{name}'] = [ordered]@{{
    Passed = $post.Passed
    HasTree = $post.HasTree
    DialogOpen = $post.DialogOpen
    Missing = @($post.Missing).Count
    Remaining = @($post.Remaining).Count
}}
"""
            )
        result = self.run_ps(
            "$result = [ordered]@{}\n"
            + "\n".join(body)
            + "\n[pscustomobject]$result | ConvertTo-Json -Compress -Depth 5"
        )
        for name, (_tree, passed, dialog_open, missing, remaining) in cases.items():
            with self.subTest(case=name):
                row = result[name]
                self.assertIs(passed, row["Passed"])
                self.assertIs(dialog_open, row["DialogOpen"])
                self.assertEqual(missing, row["Missing"])
                self.assertEqual(remaining, row["Remaining"])
        self.assertFalse(result["empty_tree"]["HasTree"])


class ScenarioSourceTests(PowerShellHelperTestCase):
    def test_helper_and_scenario_parse_as_powershell(self):
        result = self.run_ps(
            f"""
$scenarioErrors = $null
[System.Management.Automation.Language.Parser]::ParseFile({ps_quote(SCENARIO)}, [ref]$null, [ref]$scenarioErrors) | Out-Null
$helperErrors = $null
[System.Management.Automation.Language.Parser]::ParseFile({ps_quote(HELPER)}, [ref]$null, [ref]$helperErrors) | Out-Null
[pscustomobject]@{{
    ScenarioErrors = @($scenarioErrors | ForEach-Object {{ $_.ToString() }})
    HelperErrors = @($helperErrors | ForEach-Object {{ $_.ToString() }})
}} | ConvertTo-Json -Compress
"""
        )
        self.assertEqual([], result["ScenarioErrors"])
        self.assertEqual([], result["HelperErrors"])

    def test_scenario_uses_the_confirmed_wait_and_full_page_scan_for_deletions(self):
        source = SCENARIO.read_text(encoding="utf-8")
        self.assertIn("uia-postconditions.ps1", source)
        self.assertGreaterEqual(source.count("Wait-Tree-Confirmed"), 20)
        self.assertGreaterEqual(source.count("Read-FullPageTree"), 6)
        self.assertGreaterEqual(source.count("-BottomPattern"), 6)
        preset_scans = re.findall(
            r"\$(confirmPresetScan|presetScan) = Read-FullPageTree .*?-BottomPattern \$(\w+)", source
        )
        self.assertCountEqual(
            [("confirmPresetScan", "confirmPresetEmptyPattern"), ("presetScan", "presetEmptyPattern")],
            preset_scans,
        )
        self.assertGreaterEqual(source.count("Test-DeletionPostcondition"), 6)
        self.assertIn("-Description $confirmProfileDeleteDescription", source)
        self.assertIn("-Description $confirmPresetDeleteDescription", source)
        self.assertIn("-Description $profileDeleteDescription", source)
        self.assertIn("-Description $presetDeleteDescription", source)

    def test_tray_checks_read_the_scrolled_release_page_and_the_enabled_pilot_tree(self):
        source = SCENARIO.read_text(encoding="utf-8")
        self.assertIn(
            "$quitLabel = if ($Language -eq 'ru') { 'Выйти из OpenSCL4' } else { 'Quit OpenSCL4' }",
            source,
        )

        release_start = source.index("$releaseSettingsScan = Read-FullPageTree")
        release_end = source.index(
            "Check 'the default Settings page links to modular diagnostics'"
        )
        release = source[release_start:release_end]
        self.assertIn("-TopPattern ([regex]::Escape($appearance))", release)
        self.assertIn("-BottomPattern ([regex]::Escape($quitLabel))", release)
        self.assertIn("$releaseSettingsScan.Complete", release)
        self.assertIn(
            "$releaseSettingsScan.Tree -match \"CheckBox name='$presetsItem'\"", release
        )
        self.assertIn(
            "$releaseSettingsScan.Tree -match \"CheckBox name='$airplaneItem'\"", release
        )
        self.assertIn(
            "-not ($releaseSettingsScan.Tree -match \"CheckBox name='LDAC'\")", release
        )
        self.assertIn("Scroll-Top", release)
        self.assertNotIn("($tree -match \"CheckBox name='$presetsItem'\")", release)

        tray_on = source.index(
            "Check 'Space turns the notification area icon on and saves it'"
        )
        tray_off = source.index("Check 'the icon choice is saved off again'", tray_on)
        enabled = source[tray_on:tray_off]
        self.assertIn("Wait-Tree-Condition", enabled)
        self.assertIn("$trayOnTree = Read-Tree", enabled)
        self.assertIn("CheckBox name='LDAC'", enabled)
        self.assertIn("CheckBox name='$batteryItem'", enabled)
        self.assertIn("CheckBox name='$traySoundModeItem'", enabled)
        self.assertIn("CheckBox name='$airplaneItem'", enabled)
        self.assertIn("CheckBox name='$quickPresetItem'", enabled)
        self.assertNotIn("$settingsTree -match \"CheckBox name='LDAC'\"", source)
        self.assertLess(
            source.index("$trayOnTree = Read-Tree"),
            source.index("the Windows pilot with the icon on offers no LDAC tray choice"),
        )
        self.assertIn(
            "$airplaneItem = if ($Language -eq 'ru') { 'Режим полёта' } else { 'Airplane Mode' }",
            source,
        )
        self.assertIn("Tab reaches the Airplane Mode CheckRow", source)
        self.assertIn("Space on the Airplane Mode CheckRow saves the unchecked state", source)
        self.assertIn("Space on the Airplane Mode CheckRow saves the checked state again", source)
        self.assertIn("Wait-Config 'airplaneMode = false'", source)
        self.assertIn("Wait-Config 'airplaneMode = true'", source)
        self.assertIn("'Режим полёта'", source)

    def test_a_lower_ldac_row_is_rejected_by_the_full_page_tray_check(self):
        top = (
            "Text name='Appearance'\n"
            "Button name='Notification area icon' toggle=On\n"
            "CheckBox name='Battery' toggle=On\n"
            "CheckBox name='Sound mode' toggle=On\n"
            "CheckBox name='Airplane Mode' toggle=On\n"
        )
        lowered = top + "CheckBox name='Quick presets' toggle=On\nCheckBox name='LDAC' toggle=On\n"
        bottom = lowered + "Button name='Quit OpenSCL4'\n"
        result = self.run_ps(
            f"""
$script:reads = 0
$trees = @({ps_quote(top)}, {ps_quote(top)}, {ps_quote(lowered)}, {ps_quote(bottom)}, {ps_quote(bottom)}, {ps_quote(bottom)})
$script:last = ''
$reader = {{
    if ($script:reads -lt $trees.Count) {{ $script:last = $trees[$script:reads] }}
    $script:reads += 1
    return $script:last
}}
$scan = Read-FullPageTree -ReadTree $reader -ScrollTop {{ $script:reads = 0 }} -ScrollDown {{ }} -TopPattern {ps_quote(rx("Appearance"))} -BottomPattern {ps_quote(rx("Button name='Quit OpenSCL4'"))} -MaxNotches 6 -StableReads 2
$battery = $scan.Tree -match "CheckBox name='Battery'"
$modes = $scan.Tree -match "CheckBox name='Sound mode'"
$airplane = $scan.Tree -match "CheckBox name='Airplane Mode'"
$presets = $scan.Tree -match "CheckBox name='Quick presets'"
$hasLdac = $scan.Tree -match "CheckBox name='LDAC'"
[pscustomobject]@{{
    Complete = $scan.Complete
    Battery = $battery
    Modes = $modes
    Airplane = $airplane
    Presets = $presets
    HasLdac = $hasLdac
    Passed = ($scan.Complete -and $battery -and $modes -and $airplane -and $presets -and -not $hasLdac)
}} | ConvertTo-Json -Compress
"""
        )
        self.assertTrue(result["Complete"])
        self.assertTrue(result["Battery"])
        self.assertTrue(result["Modes"])
        self.assertTrue(result["Airplane"])
        self.assertTrue(result["Presets"])
        self.assertTrue(
            result["HasLdac"],
            "the lower viewport LDAC row must be present in the full-page tree",
        )
        self.assertFalse(
            result["Passed"],
            "the Windows tray check must reject the tree when LDAC is present",
        )


if __name__ == "__main__":
    unittest.main()
