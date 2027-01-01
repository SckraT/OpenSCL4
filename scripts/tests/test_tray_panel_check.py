import json
import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
HELPER = ROOT / "scripts" / "tray-check-helpers.ps1"
SCENARIO = ROOT / "scripts" / "tray-panel-check.ps1"
PWSH = shutil.which("pwsh")


def ps_quote(value):
    return "'" + str(value).replace("'", "''") + "'"


def ps_json(value):
    return ps_quote(json.dumps(value, ensure_ascii=False))


class PowerShellHelperTestCase(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        if PWSH is None:
            raise unittest.SkipTest("PowerShell (pwsh) is required for the tray helper tests")
        if not HELPER.is_file():
            raise AssertionError(f"{HELPER} is missing")

    def run_ps(self, body):
        preamble = [
            "$ErrorActionPreference = 'Stop'",
            "[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)",
            "$OutputEncoding = [System.Text.UTF8Encoding]::new($false)",
            f". {ps_quote(HELPER)}",
            f". {ps_quote(ROOT / 'scripts/desktop-session-events.ps1')}",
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


class PlacementAndStyleTests(PowerShellHelperTestCase):
    def test_panel_inside_work_area_without_taskbar_overlap(self):
        result = self.run_ps(
            """
$panel = [pscustomobject]@{ Left = 1679; Top = 748; Right = 2149; Bottom = 1283 }
$work = [pscustomobject]@{ Left = 0; Top = 0; Right = 2560; Bottom = 1380 }
$taskbar = [pscustomobject]@{ Left = 0; Top = 1380; Right = 2560; Bottom = 1440 }
Test-TrayWindowPlacement -PanelRect $panel -WorkArea $work -Taskbar $taskbar -ExpectedWidth 470 | ConvertTo-Json -Compress
"""
        )
        self.assertTrue(result["InsideWorkArea"])
        self.assertTrue(result["WidthMatches"])
        self.assertFalse(result["OverlapsTaskbar"])
        self.assertTrue(result["PositiveSized"])
        self.assertEqual(470, result["Width"])

    def test_panel_over_taskbar_or_with_wrong_width_is_rejected(self):
        result = self.run_ps(
            """
$panel = [pscustomobject]@{ Left = 1679; Top = 1000; Right = 2149; Bottom = 1430 }
$work = [pscustomobject]@{ Left = 0; Top = 0; Right = 2560; Bottom = 1380 }
$taskbar = [pscustomobject]@{ Left = 0; Top = 1380; Right = 2560; Bottom = 1440 }
$a = Test-TrayWindowPlacement -PanelRect $panel -WorkArea $work -Taskbar $taskbar -ExpectedWidth 470
$narrow = [pscustomobject]@{ Left = 100; Top = 100; Right = 440; Bottom = 500 }
$b = Test-TrayWindowPlacement -PanelRect $narrow -WorkArea $work -Taskbar $taskbar -ExpectedWidth 470
[pscustomobject]@{ Overlap = $a.OverlapsTaskbar; Inside = $a.InsideWorkArea; WidthMatches = $b.WidthMatches } | ConvertTo-Json -Compress
"""
        )
        self.assertTrue(result["Overlap"])
        self.assertFalse(result["Inside"])
        self.assertFalse(result["WidthMatches"])

    def test_clipped_first_show_content_does_not_fit_the_window(self):
        result = self.run_ps(
            """
$clipped = [pscustomobject]@{ Left = 1679; Top = 1088; Right = 2149; Bottom = 1283 }
$full = [pscustomobject]@{ Left = 1679; Top = 748; Right = 2149; Bottom = 1283 }
$clippedContent = @(
    [pscustomobject]@{ Left = 1679; Top = 1088; Right = 2149; Bottom = 1623 },
    [pscustomobject]@{ Left = 1764; Top = 1566; Right = 1959; Bottom = 1612 }
)
$fullContent = @(
    [pscustomobject]@{ Left = 1679; Top = 748; Right = 2149; Bottom = 1283 },
    [pscustomobject]@{ Left = 1764; Top = 1226; Right = 1959; Bottom = 1272 }
)
[pscustomobject]@{
    Clipped = (Test-TrayContentFitsWindow -PanelRect $clipped -ContentRects $clippedContent)
    Full = (Test-TrayContentFitsWindow -PanelRect $full -ContentRects $fullContent)
    Empty = (Test-TrayContentFitsWindow -PanelRect $full -ContentRects @())
} | ConvertTo-Json -Compress
"""
        )
        self.assertFalse(result["Clipped"])
        self.assertTrue(result["Full"])
        self.assertFalse(result["Empty"])

    def test_tool_window_style_bits(self):
        result = self.run_ps(
            """
[pscustomobject]@{
    Panel = (Test-TrayWindowStyle -ExStyle 0x190)
    Main = (Test-TrayWindowStyle -ExStyle 0x40110)
    Both = (Test-TrayWindowStyle -ExStyle 0x40080)
} | ConvertTo-Json -Depth 4 -Compress
"""
        )
        self.assertTrue(result["Panel"]["ToolWithoutApp"])
        self.assertFalse(result["Panel"]["AppWindow"])
        self.assertFalse(result["Main"]["ToolWithoutApp"])
        self.assertTrue(result["Main"]["AppWindow"])
        self.assertFalse(result["Both"]["ToolWithoutApp"])

    def test_rect_overlap_for_shell_tooltip_detection(self):
        result = self.run_ps(
            """
$panel = [pscustomobject]@{ Left = 1759; Top = 830; Right = 2229; Bottom = 1365 }
$tooltip = [pscustomobject]@{ Left = 2114; Top = 1304; Right = 2346; Bottom = 1375 }
$elsewhere = [pscustomobject]@{ Left = 100; Top = 100; Right = 200; Bottom = 200 }
$touching = [pscustomobject]@{ Left = 2229; Top = 900; Right = 2400; Bottom = 1000 }
[pscustomobject]@{
    Tooltip = (Test-TrayRectOverlap -First $panel -Second $tooltip)
    Elsewhere = (Test-TrayRectOverlap -First $panel -Second $elsewhere)
    TouchingEdge = (Test-TrayRectOverlap -First $panel -Second $touching)
} | ConvertTo-Json -Compress
"""
        )
        self.assertTrue(result["Tooltip"])
        self.assertFalse(result["Elsewhere"])
        self.assertFalse(result["TouchingEdge"])


class EvidenceHelperTests(PowerShellHelperTestCase):
    def test_session_events_keep_order_independently_of_message_text(self):
        result = self.run_ps(
            """
$lines = @(
    'OpenSCL4 2.14.0 (windows, x86_64)',
    '2026-12-16T09:00:00Z  INFO openscl4_desktop::session: new wording event="opened"',
    '2026-12-16T09:00:00Z  INFO other_component: event="closed"',
    '2026-12-16T09:00:01Z  INFO openscl4_desktop::session: event="lost"',
    '2026-12-16T09:00:02Z  INFO openscl4_desktop::session: connection resumed event="recovered"',
    '2026-12-16T09:01:00Z  INFO openscl4_desktop::session: libéré event="closed"'
)
[pscustomobject]@{
    Events = @(Get-DesktopSessionEvents -Lines $lines)
    Empty = @(Get-DesktopSessionEvents -Lines @('OpenSCL4 2.14.0 (windows, x86_64)', 'session opened'))
} | ConvertTo-Json -Compress
"""
        )
        self.assertEqual(["opened", "lost", "recovered", "closed"], result["Events"])
        self.assertEqual([], result["Empty"])

    def test_session_ownership_requires_matching_opens_and_closes(self):
        result = self.run_ps(
            """
[pscustomobject]@{
    Complete = Test-DesktopSessionSequence -Events @('opened','closed','opened','closed') -Sessions 2
    Overlap = Test-DesktopSessionSequence -Events @('opened','opened','closed','closed') -Sessions 2
    Missing = Test-DesktopSessionSequence -Events @('opened','closed','opened') -Sessions 2
    Fault = Test-DesktopSessionSequence -Events @('opened','lost','recovered','closed') -Sessions 1 -Recovery
    Restart = Test-DesktopSessionSequence -Events @('opened','lost','closed','opened','recovered','closed') -Sessions 1 -Recovery
} | ConvertTo-Json -Compress
"""
        )
        self.assertTrue(result["Complete"])
        self.assertTrue(result["Fault"])
        for invalid in ("Overlap", "Missing", "Restart"):
            self.assertFalse(result[invalid], invalid)

    def test_evidence_text_scrubs_known_machine_paths(self):
        result = self.run_ps(
            r"""
$text = Protect-TrayText -Text 'config=Q:\fixture\cfg log Q:\fixture\cfg\logs\openscl4.log work=Z:\fixture\tree out=Z:\fixture\tree\.local\out home=Q:\fixture\home\ExampleUser temp=Q:\fixture\home\ExampleUser\AppData\Local\Temp host=EXAMPLE-HOST' -ConfigDirectory 'Q:\fixture\cfg' -Worktree 'Z:\fixture\tree' -OutDir 'Z:\fixture\tree\.local\out' -Temp 'Q:\fixture\home\ExampleUser\AppData\Local\Temp' -UserProfile 'Q:\fixture\home\ExampleUser' -HostName 'EXAMPLE-HOST'
[pscustomobject]@{ Text = $text } | ConvertTo-Json -Compress
"""
        )
        text = result["Text"]
        self.assertNotIn("Q:\\fixture\\cfg", text)
        self.assertNotIn("Z:\\fixture\\tree", text)
        self.assertNotIn("ExampleUser", text)
        self.assertNotIn("EXAMPLE-HOST", text)
        self.assertIn("<config>", text)
        self.assertIn("<worktree>", text)
        self.assertIn("<home>", text)
        self.assertIn("<host>", text)

    def test_explicit_quit_requires_natural_zero_exit(self):
        result = self.run_ps(
            """
[pscustomobject]@{
    Natural = (Test-TrayQuitOutcome -AliveBeforeQuit $true -QuitInvoked $true -Exited $true -ExitCode 0)
    StillRunning = (Test-TrayQuitOutcome -AliveBeforeQuit $true -QuitInvoked $true -Exited $false -ExitCode -1)
    NonZero = (Test-TrayQuitOutcome -AliveBeforeQuit $true -QuitInvoked $true -Exited $true -ExitCode 1)
    Killed = (Test-TrayQuitOutcome -AliveBeforeQuit $true -QuitInvoked $true -Exited $true -ExitCode -1)
    NotInvoked = (Test-TrayQuitOutcome -AliveBeforeQuit $true -QuitInvoked $false -Exited $true -ExitCode 0)
    AlreadyDead = (Test-TrayQuitOutcome -AliveBeforeQuit $false -QuitInvoked $true -Exited $true -ExitCode 0)
} | ConvertTo-Json -Compress
"""
        )
        self.assertTrue(result["Natural"])
        self.assertFalse(result["StillRunning"])
        self.assertFalse(result["NonZero"])
        self.assertFalse(result["Killed"])
        self.assertFalse(result["NotInvoked"])
        self.assertFalse(result["AlreadyDead"])


class NativeMenuTests(PowerShellHelperTestCase):
    def menu_case(self, items, modes, absent, preset):
        return self.run_ps(
            f"""
$items = ConvertFrom-Json {ps_quote(json.dumps(items, ensure_ascii=False))}
$result = Test-TrayNativeMenu -Items $items -DeviceName 'Liberty 4 Pro' -ConnectedWord 'Connected' -SoundModeWord 'Sound mode' -QuickPresetsWord 'Quick presets' -NoPresetsWord 'No presets yet' -OpenLabel 'Open OpenSCL4' -QuitLabel 'Quit' -ModeLabels @({", ".join(ps_quote(m) for m in modes)}) -AbsentModeLabels @({", ".join(ps_quote(m) for m in absent)}) -PresetName {ps_quote(preset)}
$result | ConvertTo-Json -Depth 5 -Compress
"""
        )

    def test_full_native_menu_without_ldac_passes(self):
        items = [
            {"Title": "Liberty 4 Pro · Connected", "Enabled": False, "IsSubmenu": False, "Depth": 0, "Index": 0},
            {"Title": "Left 0% · Right 0% · Case 10%", "Enabled": False, "IsSubmenu": False, "Depth": 0, "Index": 1},
            {"Title": "", "Enabled": False, "IsSubmenu": False, "Depth": 0, "Index": 2, "Separator": True},
            {"Title": "Sound mode", "Enabled": True, "IsSubmenu": True, "Depth": 0, "Index": 3},
            {"Title": "✓ Noise Canceling", "Enabled": True, "IsSubmenu": False, "Depth": 1, "Index": 0},
            {"Title": "Transparency", "Enabled": True, "IsSubmenu": False, "Depth": 1, "Index": 1},
            {"Title": "Normal", "Enabled": True, "IsSubmenu": False, "Depth": 1, "Index": 2},
            {"Title": "Airplane Mode", "Enabled": True, "IsSubmenu": False, "Depth": 1, "Index": 3},
            {"Title": "Quick presets", "Enabled": True, "IsSubmenu": True, "Depth": 0, "Index": 4},
            {"Title": "✓ Tray 446", "Enabled": True, "IsSubmenu": False, "Depth": 1, "Index": 0},
            {"Title": "Open OpenSCL4", "Enabled": True, "IsSubmenu": False, "Depth": 0, "Index": 6},
            {"Title": "Quit", "Enabled": True, "IsSubmenu": False, "Depth": 0, "Index": 7},
        ]
        result = self.menu_case(items, ["Noise Canceling", "Transparency", "Normal", "Airplane Mode"], [], "Tray 446")
        for key in ("DeviceStatus", "BatteryLine", "ModesMenu", "ModesPresent", "AbsentModesAbsent", "PresetsMenu", "PresetPresent", "OpenItem", "QuitItem"):
            self.assertTrue(result[key], key)
        self.assertFalse(result["HasLdac"])

    def test_ldac_or_missing_items_fail(self):
        items = [
            {"Title": "Liberty 4 Pro · Connected", "Enabled": False, "IsSubmenu": False, "Depth": 0, "Index": 0},
            {"Title": "Left 0% · Right 0% · Case 10%", "Enabled": False, "IsSubmenu": False, "Depth": 0, "Index": 1},
            {"Title": "Sound mode", "Enabled": True, "IsSubmenu": True, "Depth": 0, "Index": 2},
            {"Title": "Noise Canceling", "Enabled": True, "IsSubmenu": False, "Depth": 1, "Index": 0},
            {"Title": "LDAC", "Enabled": True, "IsSubmenu": False, "Depth": 0, "Index": 3},
        ]
        result = self.menu_case(items, ["Noise Canceling", "Transparency"], [], "")
        self.assertTrue(result["HasLdac"])
        self.assertFalse(result["OpenItem"])
        self.assertFalse(result["QuitItem"])
        self.assertFalse(result["ModesPresent"])
        self.assertTrue(result["AbsentModesAbsent"])
        self.assertTrue(result["ModesMenu"])


class PanelTreeTests(PowerShellHelperTestCase):
    @staticmethod
    def tree():
        return "\n".join(
            [
                "Group name='Quick controls' enabled=True focusable=False rect=(1679,748,2149,1283)",
                "Text name='OpenSCL4' enabled=True focusable=False rect=(1739,763,2129,788)",
                "Group name='Liberty 4 Pro' enabled=True focusable=False rect=(1699,798,2129,975)",
                "Text name='Liberty 4 Pro' enabled=True focusable=False rect=(1824,813,2109,840)",
                "Text name='Connected' enabled=True focusable=False rect=(1842,850,2108,870)",
                "Text name='Left: 0 %' enabled=True focusable=False rect=(1824,880,2109,900)",
                "Text name='Right: 0 %' enabled=True focusable=False rect=(1824,910,2109,930)",
                "Text name='Case: 10 %' enabled=True focusable=False rect=(1824,940,2109,960)",
                "Group name='Sound mode' enabled=True focusable=False rect=(1699,995,2129,1100)",
                "Button name='Noise Canceling' enabled=True focusable=True rect=(1699,1030,1839,1110) toggle=On",
                "Button name='Transparency' enabled=True focusable=True rect=(1844,1030,1984,1110) toggle=Off",
                "Button name='Normal' enabled=True focusable=True rect=(1989,1030,2129,1110) toggle=Off",
                "Group name='Quick presets' enabled=True focusable=False rect=(1699,1125,2129,1180)",
                "Button name='Tray 446' enabled=True focusable=True rect=(1699,1160,1839,1200) toggle=Off",
                "Button name='Open OpenSCL4' enabled=True focusable=True rect=(1684,1218,1879,1264)",
                "Button name='Quit' enabled=True focusable=True rect=(2046,1218,2143,1264)",
            ]
        )

    def tree_case(self, tree, modes, selected, absent, presets, device="Liberty 4 Pro"):
        return self.run_ps(
            f"""
$result = Test-TrayPanelTree -Tree {ps_quote(tree)} -RootLabel 'Quick controls' -DeviceName {ps_quote(device)} -ConnectedLabel 'Connected' -BatteryLines @('Left: 0 %', 'Right: 0 %', 'Case: 10 %') -ModeLabels @({", ".join(ps_quote(m) for m in modes)}) -SelectedMode {ps_quote(selected)} -AbsentModeLabels @({", ".join(ps_quote(m) for m in absent)}) -PresetNames @({", ".join(ps_quote(p) for p in presets)}) -OpenLabel 'Open OpenSCL4' -QuitLabel 'Quit'
$result | ConvertTo-Json -Compress
"""
        )

    def test_complete_panel_tree_passes_without_ldac_or_identifiers(self):
        result = self.tree_case(self.tree(), ["Noise Canceling", "Transparency", "Normal"], "Noise Canceling", [], ["Tray 446"])
        for key in ("HasRoot", "DeviceAndStatus", "Batteries", "Modes", "Presets", "OpenButton", "QuitButton"):
            self.assertTrue(result[key], key)
        self.assertFalse(result["HasLdac"])
        self.assertFalse(result["HasMacOrDrivePath"])

    def test_panel_tree_rejects_ldac_identifier_and_wrong_selection(self):
        tree = self.tree().replace("toggle=On", "toggle=Off", 1).replace("Button name='Quit'", "Button name='LDAC'") + "\nText name='AA:BB:CC:DD:EE:FF'"
        result = self.tree_case(tree, ["Noise Canceling", "Transparency", "Normal"], "Noise Canceling", [], ["Tray 446"])
        self.assertTrue(result["HasLdac"])
        self.assertTrue(result["HasMacOrDrivePath"])
        self.assertFalse(result["Modes"])
        self.assertFalse(result["QuitButton"])

    def test_mac_like_address_and_fake_drive_path_are_detected_individually(self):
        base = self.tree_case(self.tree(), ["Noise Canceling", "Transparency", "Normal"], "Noise Canceling", [], ["Tray 446"])
        mac = self.tree_case(self.tree() + "\nText name='AA:BB:CC:DD:EE:FF'", ["Noise Canceling", "Transparency", "Normal"], "Noise Canceling", [], ["Tray 446"])
        path = self.tree_case(self.tree() + "\nText name='Q:\\fixture\\file.txt'", ["Noise Canceling", "Transparency", "Normal"], "Noise Canceling", [], ["Tray 446"])
        self.assertFalse(base["HasMacOrDrivePath"])
        self.assertTrue(mac["HasMacOrDrivePath"])
        self.assertTrue(path["HasMacOrDrivePath"])

    def test_a3949_without_sound_modes_has_no_mode_group_or_anc(self):
        tree = "\n".join(
            [
                "Group name='Quick controls' enabled=True focusable=False rect=(1759,1080,2229,1365)",
                "Group name='P20i / P25i / R50i' enabled=True focusable=False rect=(1779,1130,2209,1277)",
                "Text name='P20i / P25i / R50i' enabled=True focusable=False rect=(1904,1145,2189,1172)",
                "Text name='Connected' enabled=True focusable=False rect=(1922,1182,2188,1202)",
                "Text name='Left: 100 %' enabled=True focusable=False rect=(1904,1212,2189,1232)",
                "Text name='Right: 80 %' enabled=True focusable=False rect=(1904,1242,2189,1262)",
                "Button name='Open OpenSCL4' enabled=True focusable=True rect=(1764,1308,1959,1354)",
                "Button name='Quit' enabled=True focusable=True rect=(2126,1308,2223,1354)",
            ]
        )
        result = self.run_ps(
            f"""
$result = Test-TrayPanelTree -Tree {ps_quote(tree)} -RootLabel 'Quick controls' -DeviceName 'P20i / P25i / R50i' -ConnectedLabel 'Connected' -BatteryLines @('Left: 100 %', 'Right: 80 %') -ModeLabels @() -SelectedMode '' -AbsentModeLabels @('Noise Canceling', 'Transparency', 'Normal', 'Airplane Mode') -PresetNames @() -OpenLabel 'Open OpenSCL4' -QuitLabel 'Quit'
$result | ConvertTo-Json -Compress
"""
        )
        self.assertTrue(result["HasRoot"])
        self.assertTrue(result["DeviceAndStatus"])
        self.assertTrue(result["Batteries"])
        self.assertTrue(result["Modes"])
        self.assertTrue(result["AbsentModesAbsent"])
        self.assertTrue(result["OpenButton"])
        self.assertFalse(result["HasLdac"])

    def test_model_without_presets_rejects_an_empty_preset_group_or_stray_button(self):
        base = "\n".join(
            [
                "Group name='Quick controls' enabled=True focusable=False rect=(1759,1080,2229,1365)",
                "Group name='P20i / P25i / R50i' enabled=True focusable=False rect=(1779,1130,2209,1277)",
                "Text name='P20i / P25i / R50i' enabled=True focusable=False rect=(1904,1145,2189,1172)",
                "Text name='Connected' enabled=True focusable=False rect=(1922,1182,2188,1202)",
                "Text name='Left: 100 %' enabled=True focusable=False rect=(1904,1212,2189,1232)",
                "Button name='Open OpenSCL4' enabled=True focusable=True rect=(1764,1308,1959,1354)",
                "Button name='Quit' enabled=True focusable=True rect=(2126,1308,2223,1354)",
            ]
        )
        extra_group = base.replace(
            "Button name='Open OpenSCL4'",
            "Group name='Quick presets' enabled=True focusable=False rect=(1779,1280,2209,1300)\nButton name='Open OpenSCL4'",
        )
        stray_button = base.replace(
            "Button name='Open OpenSCL4'",
            "Button name='Ghost preset' enabled=True focusable=True rect=(1779,1280,2209,1300)\nButton name='Open OpenSCL4'",
        )
        result = self.run_ps(
            f"""
function Check-Tree([string]$tree) {{
  return Test-TrayPanelTree -Tree $tree -RootLabel 'Quick controls' -DeviceName 'P20i / P25i / R50i' -ConnectedLabel 'Connected' -BatteryLines @('Left: 100 %') -ModeLabels @() -SelectedMode '' -AbsentModeLabels @('Noise Canceling') -PresetNames @() -OpenLabel 'Open OpenSCL4' -QuitLabel 'Quit'
}}
$clean = Check-Tree {ps_quote(base)}
$group = Check-Tree {ps_quote(extra_group)}
$button = Check-Tree {ps_quote(stray_button)}
[pscustomobject]@{{ Clean = $clean.Presets; ExtraGroup = $group.Presets; StrayButton = $button.Presets }} | ConvertTo-Json -Compress
"""
        )
        self.assertTrue(result["Clean"])
        self.assertFalse(result["ExtraGroup"])
        self.assertFalse(result["StrayButton"])


class ScenarioSourceTests(PowerShellHelperTestCase):
    def test_scenario_parses_as_powershell(self):
        self.assertTrue(SCENARIO.is_file(), f"{SCENARIO} is missing")
        result = self.run_ps(
            f"""
$errors = $null
[System.Management.Automation.Language.Parser]::ParseFile({ps_quote(SCENARIO)}, [ref]$null, [ref]$errors) | Out-Null
[pscustomobject]@{{ Errors = @($errors | ForEach-Object {{ $_.ToString() }}) }} | ConvertTo-Json -Compress
"""
        )
        self.assertEqual([], result["Errors"])

    def test_scenario_drives_real_os_input_and_uia(self):
        source = SCENARIO.read_text(encoding="utf-8")
        self.assertIn("tray-check-helpers.ps1", source)
        for token in ("SetCursorPos", "mouse_event", "keybd_event", "Set-WindowsUiaForeground", "GetWindowLongPtr"):
            self.assertIn(token, source)
        for token in ("AutomationElement", "FocusedElement", "TogglePattern", "InvokePattern"):
            self.assertIn(token, source)
        self.assertNotIn("Click-PanelButton-ForTest", source)  # no callback substitute
        self.assertIn("Test-TrayContentFitsWindow", source)
        self.assertIn("Test-TrayNativeMenu", source)
        self.assertIn("Test-TrayPanelTree", source)
        self.assertIn("the first left click opens the panel at the height its content needs", source)
        self.assertIn("LDAC", source)
        self.assertIn("Get-DesktopSessionEvents", source)
        self.assertIn("second launch", source.lower())
        self.assertIn("Open OpenSCL4", source)
        self.assertIn("Quit", source)
        self.assertIn("turning the tray-item choices off removes the battery, sound mode and preset sections from the panel", source)
        self.assertIn("turning the tray-item choices off removes the battery, sound mode and preset entries from the native menu without restart", source)
        self.assertIn("Park-PanelCursor", source)
        self.assertIn("Get-ShellPopupsOver", source)
        self.assertIn("Xaml_WindowedPopupClass", source)
        self.assertIn("no shell tooltip popup overlaps the panel before its first-show screenshot", source)
        self.assertIn("the fresh main window shows the new confirmed Normal mode (slider 6), different from the pre-hide position", source)
        self.assertIn("the Overview quick toggle still offers LDAC for the supported $deviceName device", source)
        self.assertIn("the Sound and effects page on the tested path still offers the enabled LDAC control for the supported $deviceName device", source)
        self.assertIn("Test-TrayQuitOutcome", source)
        self.assertNotIn("forcedTermination", source)
        self.assertIn("Assert-MainLdacControls", source)
        self.assertIn("if ($Device -eq 'A3062')", source)
        self.assertNotIn("SliderInitial", source)
        self.assertNotIn("HasIdentifier", source)
        # Match the shape of a drive-qualified path without spelling any machine-specific path literally.
        self.assertIsNone(re.search(r"[A-Za-z]:[\\/]", source), "scenario source contains a literal drive path")
        self.assertIn("<build>/debug/openscl4.exe", source)
        self.assertIn("carries no MAC-like address or drive path", source)
        self.assertIn("carries no MAC-like device address", source)
        self.assertIn("Invoke-TrayFaultAcceptance", source)
        self.assertIn("ValidateSet('virtual', 'virtual-one-earbud', 'virtual-fault')", source)
        self.assertIn("ValidateSet('tray', 'fault')", source)
        self.assertIn("OPENSCL4_TEST_FAULT_DIR", source)
        self.assertNotIn("Get-ReleaseLifecycleEvents", source)
        self.assertIn("$process = Start-Process -FilePath $ExePath -PassThru", source)
        self.assertIn("Set-Content -LiteralPath (Join-Path $faultDirectory 'drop')", source)
        self.assertIn("Set-Content -LiteralPath (Join-Path $faultDirectory 'recover')", source)
        self.assertIn("Set-TrayItemCheckBoxState", source)
        self.assertIn("'airplaneMode'", source)
        self.assertIn("settings-tray-choices", source)
        for expected in (
            "the app log records the initial A3954 session opened before any target switch",
            "the target switch closed the initial A3954 session before opening the saved $Device session",
            "the main window confirms the A3949 one-earbud state and the missing right battery",
            "the one-earbud main window explains the unavailable equalizer/LDAC and that both earbuds are needed",
            "the panel after the target switch shows only the new target, without the previous A3954 name or case battery",
            "the native menu after the target switch shows only the new target, without the previous A3954 name or case battery",
            "the app log records one session at a time, each opened session closed before the explicit exit",
            "the open tray panel switches to Reconnecting after the drop",
            "the reconnecting panel keeps the three mode tiles visible but disables every one",
            "the disabled Normal click was delivered to the panel without leaving the Reconnecting state",
            "the recovered panel keeps Noise Canceling selected and Normal unselected: the refused command was not replayed",
            "recovery stays inside the one opened session (no second opened or closed event)",
            "the fault scenario keeps one session: opened once and closed once after the final Quit",
            "the fault log records exactly one link loss and one confirmed recovery",
            "the app log shows the transport session was closed after the last user action",
            "the release log records the app version and no error",
            "the Settings page offers the tray-item choices for battery, sound mode, airplane mode and quick presets",
            "the Settings page publishes the optional Airplane Mode tray choice checked by default",
            "the optional Airplane Mode tray choice saves off without a restart",
            "with Airplane Mode off the panel keeps the other three modes, the confirmed selected Normal mode and its preset, and drops Airplane Mode",
            "with Airplane Mode off the native menu keeps the other three modes and its preset, and drops only Airplane Mode",
            "the optional Airplane Mode tray choice can be enabled again and saves true without restart",
            "-AbsentModeLabels $profile.AbsentModes",
            "enabling the Airplane Mode tray choice again restores the panel modes exactly as this path offers them",
            "enabling the Airplane Mode tray choice again restores the native menu modes exactly as this path offers them",
        ):
            self.assertIn(expected, source)
        self.assertNotIn("the legacy controller emits no opened/closed lifecycle lines", source)


if __name__ == "__main__":
    unittest.main()
