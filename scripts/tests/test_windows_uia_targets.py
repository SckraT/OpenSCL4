import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from uuid import uuid4


ROOT = Path(__file__).resolve().parents[2]
PWSH = shutil.which("pwsh")
IMPORT_FUNCTIONS = r"""
$ErrorActionPreference = 'Stop'
function Import-ScenarioFunctions([string]$path, [string[]]$names) {
    $tree = [System.Management.Automation.Language.Parser]::ParseFile(
        (Join-Path (Get-Location) $path), [ref]$null, [ref]$null)
    foreach ($name in $names) {
        $definition = $tree.Find({
            param($node)
            $node -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -eq $name
        }, $true)
        if ($null -eq $definition) { throw "Missing scenario function: $name" }
        . ([scriptblock]::Create(($definition.Extent.Text -replace '^function ', 'function script:')))
    }
}
"""


APP_FUNCTIONS = IMPORT_FUNCTIONS + r"""
$path = 'scripts/desktop-app-check.ps1'
. './scripts/desktop-session-events.ps1'
. './scripts/windows-uia-guard.ps1'
"""


class WindowsUiaTargetTests(unittest.TestCase):
    @unittest.skipUnless(PWSH, "PowerShell is required for the Windows UIA script tests")
    def test_device_switches_can_stack_without_overlapping_or_leaving_the_window(self):
        source = r"""
Import-ScenarioFunctions $path @('Test-SettingRowPlacement')
$bounds = @{ Left = 100; Right = 900 }
$label = @{ Left = 120; Right = 620; Bottom = 80 }
$control = @{ Left = 640; Right = 680; Top = 60 }
if (-not (Test-SettingRowPlacement $bounds $label $control)) { throw 'Rejected a side-by-side row' }
$control = @{ Left = 120; Right = 160; Top = 88 }
if (-not (Test-SettingRowPlacement $bounds $label $control)) { throw 'Rejected a stacked row' }
$control.Top = 78
if (Test-SettingRowPlacement $bounds $label $control) { throw 'Accepted an overlapping row' }
$control.Top = 88
$label.Right = 901
if (Test-SettingRowPlacement $bounds $label $control) { throw 'Accepted a clipped label' }
"""
        self.run_ps(APP_FUNCTIONS + source)

    @unittest.skipUnless(PWSH, "PowerShell is required for the Windows UIA script tests")
    def test_log_filter_and_debug_overrides_are_absent_during_the_run_then_restored(self):
        source = r"""
$ErrorActionPreference = 'Stop'
. './scripts/windows-uia-guard.ps1'
$env:RUST_LOG = 'off'
$env:OPENSCL4_TEST_FAULT_DIR = 'caller'
Remove-Item Env:OPENSCL4_TEST_OPENER -ErrorAction SilentlyContinue
$previous = Get-WindowsUiaEnvironment
Set-WindowsUiaEnvironment $previous -Clear
foreach ($name in $previous.Keys) {
    if ($null -ne [Environment]::GetEnvironmentVariable($name, 'Process')) {
        throw "$name is still present. An empty RUST_LOG suppresses the session events."
    }
}
$env:OPENSCL4_TEST_OPENER = 'virtual'
Set-WindowsUiaEnvironment $previous
if ($env:RUST_LOG -ne 'off' -or $env:OPENSCL4_TEST_FAULT_DIR -ne 'caller' -or
    $null -ne [Environment]::GetEnvironmentVariable('OPENSCL4_TEST_OPENER', 'Process')) {
    throw 'The inherited log filter or absent opener was not restored.'
}
"""
        self.run_ps(source)

    @unittest.skipUnless(PWSH, "PowerShell is required for the Windows UIA script tests")
    def test_tray_fault_injection_keeps_the_callers_files_and_environment(self):
        source = r"""
$ErrorActionPreference = 'Stop'
. './scripts/windows-uia-guard.ps1'
$env:OPENSCL4_TEST_FAULT_DIR = 'caller'
$env:OPENSCL4_TEST_EXPORT_PATH = 'caller.zip'
$env:RUST_LOG = 'off'
$previous = Get-WindowsUiaEnvironment
if ($previous.OPENSCL4_TEST_FAULT_DIR -ne 'caller' -or
    $previous.OPENSCL4_TEST_EXPORT_PATH -ne 'caller.zip' -or $previous.RUST_LOG -ne 'off') {
    throw 'The scenario lost inherited environment values'
}
$one = New-WindowsUiaTempDirectory -Parent $PWD.Path
$two = New-WindowsUiaTempDirectory -Parent $PWD.Path
if ($one -eq $two -or (Split-Path -Parent $one) -ne $PWD.Path -or
    (Test-Path -LiteralPath (Join-Path $one 'drop')) -or
    (Test-Path -LiteralPath (Join-Path $one 'recover'))) {
    throw 'The fault triggers share a caller or another scenario directory'
}
"""
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "scripts").mkdir()
            shutil.copy(ROOT / "scripts/windows-uia-guard.ps1", root / "scripts")
            for name in ("drop", "recover"):
                (root / name).write_text("caller", encoding="utf-8")
            self.run_ps(source, cwd=root)
            for name in ("drop", "recover"):
                self.assertEqual("caller", (root / name).read_text(encoding="utf-8"))

    @unittest.skipUnless(PWSH, "PowerShell is required for the Windows UIA script tests")
    def test_layout_rows_keep_dialog_order_across_clipped_views(self):
        source = r"""
Import-ScenarioFunctions $path @('Read-LayoutRows')
$layoutTitle = 'Layout editor'
function Scroll-Window([int]$notches) { $script:bottom = $notches -gt 0 }
function Read-Tree {
    # The sidebar repeats the last card name, and a hidden card occurs in both viewports.
    $lines = @("Button name='$($names[3])' toggle=On", "Text name='$heading'", "Button name='Standard' toggle=On")
    if (-not $script:bottom) { $lines += "Button name='$($names[0])' toggle=On" }
    if ($includePower) { $lines += "Button name='$($names[1])' toggle=Off" }
    if ($script:bottom) {
        $lines += "Button name='$($names[2])' toggle=On"
        $lines += "Button name='$($names[3])' toggle=Off"
    }
    return $lines -join "`n"
}
foreach ($names in @(
    @('Comfort', 'Power and prompts', 'Connections', 'Case'),
    @('Комфорт', 'Питание и подсказки', 'Подключения', 'Кейс')
)) {
    $heading = $layoutTitle
    $includePower = $true
    $rows = @(Read-LayoutRows $names)
    if (($rows -join ',') -ne ($names -join ',')) { throw "Wrong card order: $rows" }

    $includePower = $false
    $rows = @(Read-LayoutRows $names)
    if (($rows -join ',') -ne ($names[0,2,3] -join ',')) { throw "Invented a missing card: $rows" }

    $heading = "$layoutTitle preview"
    if (@(Read-LayoutRows $names).Count -ne 0) { throw 'Read cards outside the layout editor' }
}
"""
        self.run_ps(APP_FUNCTIONS + source)

    @unittest.skipUnless(PWSH, "PowerShell is required for the Windows UIA script tests")
    def test_runs_keep_separate_results_and_honour_explicit_output(self):
        source = r"""
$ErrorActionPreference = 'Stop'
. './windows-uia-guard.ps1'
$root = (Get-Location).Path
$first = New-WindowsUiaResultsDirectory $root
Set-Content -LiteralPath (Join-Path $first 'capture.png') -Value 'previous'
$second = New-WindowsUiaResultsDirectory $root
if ($first -eq $second -or (Test-Path (Join-Path $second 'capture.png'))) {
    throw 'The second run reused the first run directory.'
}
foreach ($directory in $first, $second) {
    if (-not (Test-Path -LiteralPath $directory -PathType Container) -or
        (Split-Path -Parent $directory) -ne (Join-Path $root '.local/uia')) {
        throw "Unexpected results directory $directory"
    }
}
$custom = New-WindowsUiaResultsDirectory $root 'custom output'
if ($custom -ne (Join-Path $root 'custom output')) { throw 'Lost explicit output directory.' }
"""
        with tempfile.TemporaryDirectory() as directory:
            shutil.copy(ROOT / "scripts/windows-uia-guard.ps1", directory)
            self.run_ps(source, cwd=Path(directory))

    @unittest.skipUnless(PWSH, "PowerShell is required for the Windows UIA script tests")
    def test_cleanup_cannot_touch_inherited_processes_or_paths(self):
        source = r"""
Import-ScenarioFunctions $path @('Remove-OwnedAppResources')
$text = Get-Content -LiteralPath $path -Raw
$tree = [System.Management.Automation.Language.Parser]::ParseFile(
    (Join-Path (Get-Location) $path), [ref]$null, [ref]$null)
$main = $tree.Find({
    param($node)
    $node -is [System.Management.Automation.Language.TryStatementAst] -and
    $null -ne $node.Finally -and $node.Finally.Extent.Text.Contains('-Processes @(') -and
    $node.Finally.Extent.Text.Contains('Set-WindowsUiaEnvironment $previousEnvironment')
}, $true)
$start = $text.IndexOf('$process = $savedProcess')
$before = [scriptblock]::Create($text.Substring($start, $main.Extent.StartOffset - $start))
$body = $main.Finally.Extent.Text.Trim()
$cleanup = [scriptblock]::Create($body.Substring(1, $body.Length - 2))

$script:killed = [System.Collections.Generic.List[int]]::new()
$script:removed = [System.Collections.Generic.List[string]]::new()
function New-TestProcess([int]$id) {
    $fake = [pscustomobject]@{ Id = $id; HasExited = $false }
    $fake | Add-Member ScriptMethod Kill { $script:killed.Add($this.Id) }
    $fake | Add-Member ScriptMethod WaitForExit { param($timeout) return $true }
    return $fake
}
function Remove-Item([string]$LiteralPath, [switch]$Recurse, [switch]$Force, $ErrorAction) {
    $script:removed.Add($LiteralPath)
}
function Set-Content {}
function Evidence-Name { return 'ignored' }
function Scrub {}
$process = New-TestProcess 99
$devicesProcess = New-TestProcess 98
$libraryConfig = 'caller-library'
$devicesConfig = 'caller-devices'
$env:OPENSCL4_TEST_OPEN_URI_PATH = 'caller-issue.txt'
$TrayOnly = $true
& {
    $configDirectory = 'scenario-config'
    $OutDir = (Get-Location).Path
    . $before
    $crumbProcess = New-TestProcess 31
    $crumbConfig = 'scenario-crumb'
    $env:OPENSCL4_TEST_OPEN_URI_PATH = 'scenario-issue.txt'
    . $cleanup
}
if (($killed -join ',') -ne '31' -or ($removed -join ',') -ne 'scenario-crumb,scenario-config' -or
    $env:OPENSCL4_TEST_OPEN_URI_PATH -ne 'caller-issue.txt') {
    throw "Cleanup crossed scope boundaries: killed=$($killed -join ',') removed=$($removed -join ',')"
}

$ring = $tree.Find({
    param($node)
    $node -is [System.Management.Automation.Language.TryStatementAst] -and
    $null -ne $node.Finally -and $node.Finally.Extent.Text.Contains('Close-AppWindow $ringHandle')
}, $true)
$body = $ring.Finally.Extent.Text.Trim()
$ringCleanup = [scriptblock]::Create($body.Substring(1, $body.Length - 2))
function Close-AppWindow { throw 'The ring window disappeared' }
$killed.Clear()
$removed.Clear()
& {
    $ringProcess = New-TestProcess 45
    $ringHandle = [IntPtr]44
    $ringConfig = 'scenario-ring'
    $configDirectory = 'scenario-main'
    try {
        . $ringCleanup
        throw 'Close-AppWindow failure unexpectedly disappeared'
    } catch {
        if ($_.Exception.Message -ne 'The ring window disappeared') { throw }
    }
}
if (($killed -join ',') -ne '45' -or ($removed -join ',') -ne 'scenario-ring') {
    throw 'The ring process or configuration leaked after its window disappeared'
}
"""
        self.run_ps(APP_FUNCTIONS + source)

    @unittest.skipUnless(PWSH, "PowerShell is required for the Windows UIA script tests")
    def test_tray_restore_requires_a_clean_second_exit_and_rebinds_the_capture(self):
        source = r"""
Import-ScenarioFunctions $path @('Invoke-TrayRestoreScenario', 'Remove-OwnedAppResources')
Add-Type 'public static class DesktopNative { public static bool IsWindowVisible(System.IntPtr hwnd) { return false; } }'
$Language = 'en'
$ExePath = 'fixture.exe'
$window = 'stale library window'
$windowProcessId = 99
$log = [System.Collections.Generic.List[string]]::new()
function Start-Sleep {}
function Close-AppWindow {}
function Find-AppWindow([int]$processId) {
    if ($processId -ne 31) { throw "Unexpected window owner $processId" }
    return [IntPtr]44
}
function Get-AppAutomationElement([IntPtr]$hwnd, [int]$processId) {
    if ($hwnd -ne [IntPtr]44 -or $processId -ne 31) { throw 'The restored window was not selected' }
    return 'restored tray window'
}
function Save-Screenshot([string]$name, [IntPtr]$hwnd) {
    if ($name -ne 'tray-restored' -or $hwnd -ne [IntPtr]44 -or $window -ne 'restored tray window' -or $windowProcessId -ne 31) {
        throw 'The tray screenshot used a stale window'
    }
    $script:captured = $true
}
function Check([string]$name, [bool]$value) { $script:outcomes[$name] = $value }
function Start-Process($FilePath, $ArgumentList, [switch]$PassThru, [switch]$NoNewWindow, $RedirectStandardError) {
    if ($RedirectStandardError) {
        Set-Content -LiteralPath $RedirectStandardError -Value ''
        $logs = Join-Path (Split-Path $RedirectStandardError) 'logs'
        New-Item -ItemType Directory -Path $logs | Out-Null
        Set-Content -LiteralPath (Join-Path $logs 'openscl4.log') -Value 'INFO openscl4_desktop::session: running event="opened"'
        $fake = [pscustomobject]@{ Id = 31; HasExited = $false; ExitCode = 0 }
    } else {
        $fake = [pscustomobject]@{ Id = 55; HasExited = $script:secondExited; ExitCode = $script:secondCode }
    }
    $fake | Add-Member ScriptMethod WaitForExit { param($timeout) return $this.HasExited }
    $fake | Add-Member ScriptMethod Kill { $this.HasExited = $true }
    return $fake
}
foreach ($case in @(@{ Exited = $true; Code = 0 }, @{ Exited = $true; Code = 7 }, @{ Exited = $false; Code = 0 })) {
    $script:secondExited = $case.Exited
    $script:secondCode = $case.Code
    $script:outcomes = @{}
    $script:captured = $false
    Invoke-TrayRestoreScenario
    if (-not $script:outcomes['the restore opened no second session']) { throw 'The session opening was missed' }
    if (-not $script:captured -or -not $script:outcomes['a second start restores the hidden window']) {
        throw 'The restored window was not captured'
    }
    if ($script:outcomes['the second app launch exits normally with code zero'] -ne ($case.Exited -and $case.Code -eq 0)) {
        throw 'A crashed or hung second launch was accepted'
    }
}
"""
        self.run_ps(APP_FUNCTIONS + source)

    @unittest.skipUnless(PWSH, "PowerShell is required for the Windows UIA script tests")
    def test_tray_evidence_discards_foreign_focus_and_pixels(self):
        source = r"""
Import-ScenarioFunctions 'scripts/tray-panel-check.ps1' @(
    'Test-PanelWindow', 'Get-CaptureTarget', 'Get-FocusedInfo', 'Save-WindowCapture')
Add-Type @'
public static class TrayNative {
    public class WindowInfo {
        public bool Visible = true;
        public uint ProcessId = 31;
        public string ClassName = "Window Class";
        public string Title = "openscl4";
        public int Width = 12, Height = 12;
    }
    public static bool Visible = true;
    public static long Active = 44;
    public static int PaintCalls = 0;
    public static WindowInfo Info(long hwnd) { return new WindowInfo { Visible = Visible }; }
    public static long Foreground() { return Active; }
    public static bool PrintWindow(System.IntPtr hwnd, System.IntPtr dc, int flags) {
        PaintCalls++;
        Active = 70;
        return true;
    }
}
'@
$script:appPid = 31
$panelTitle = 'openscl4'
$stem = 'fixture'
$OutDir = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
function Add-Log {}
[TrayNative]::Visible = $false
if (Save-WindowCapture 'hidden-panel' 44 Panel) { throw 'A hidden panel was captured' }
[TrayNative]::Visible = $true
[TrayNative]::Active = 70
if (Save-WindowCapture 'foreign-foreground' 44 Panel) { throw 'A foreground window from another app was captured' }
if ([TrayNative]::PaintCalls -ne 0) { throw 'A missing target was sent to PrintWindow' }

[TrayNative]::Active = 44
$script:foreignNameReads = 0
function Get-UiaFocusedElement {
    $info = [pscustomobject]@{ ProcessId = 70 }
    $info | Add-Member ScriptProperty Name { $script:foreignNameReads++; return 'foreign window' }
    return [pscustomobject]@{ Current = $info }
}
if ((Get-FocusedInfo 44) -or $foreignNameReads -ne 0) { throw 'A foreign focus name reached evidence' }

if ($IsWindows) {
    New-Item -ItemType Directory -Path $OutDir | Out-Null
    try {
        if ((Save-WindowCapture 'lost-foreground' 44 Panel) -or @(Get-ChildItem -LiteralPath $OutDir).Count -ne 0) {
            throw 'A capture was saved after the panel lost the foreground'
        }
        if ([TrayNative]::PaintCalls -ne 1) { throw 'The capture never reached PrintWindow' }
    } finally { Remove-Item -LiteralPath $OutDir -Recurse -Force }
}
"""
        self.run_ps(IMPORT_FUNCTIONS + source)

    @unittest.skipUnless(PWSH and sys.platform == "win32", "PowerShell on Windows is required")
    def test_both_entry_points_share_and_release_the_desktop_guard(self):
        source = r"""
$ErrorActionPreference = 'Stop'
$exe = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString() + '.exe')
$name = 'Local\OpenSCL4.WindowsUia'
$created = $false
$held = [System.Threading.Mutex]::new($true, $name, [ref]$created)
if (-not $created) { $held.Dispose(); throw 'The Windows UIA desktop is in use.' }
try {
    foreach ($scenario in 'scripts/desktop-app-check.ps1', 'scripts/tray-panel-check.ps1') {
        # A separate PowerShell must reject the run before it tries to find the test executable.
        $output = & (Get-Process -Id $PID).Path -NoProfile -NonInteractive -File $scenario -ExePath $exe 2>&1
        if ($LASTEXITCODE -eq 0 -or ($output -join ' ') -notmatch 'Another OpenSCL4 UI Automation run is active') {
            throw "$scenario did not reject another process's lock: $output"
        }
    }
    try {
        & './scripts/tray-panel-check.ps1' -ExePath $exe
        throw 'A nested run did not reject the lock.'
    } catch {
        if ($_.Exception.Message -notlike 'Another OpenSCL4 UI Automation run is active*') { throw }
    }
} finally {
    $held.ReleaseMutex()
    $held.Dispose()
}

# Only the fixture controls whether the process scan reports a running application.
$env:OPENSCL4_UIA_GUARD_TEST_APP_RUNNING = '1'
try {
    & './scripts/tray-panel-check.ps1' -ExePath $exe
    throw 'The scenario should have rejected the existing application.'
} catch {
    if ($_.Exception.Message -notlike 'Another openscl4 process is active (12345)*') { throw }
} finally {
    Remove-Item Env:OPENSCL4_UIA_GUARD_TEST_APP_RUNNING
}

# The tray script acquires the guard, then fails path validation without touching the application.
try {
    & './scripts/tray-panel-check.ps1' -ExePath $exe
    throw 'The missing executable should have failed validation.'
} catch {
    if ($_.FullyQualifiedErrorId -notlike 'PathNotFound,*') { throw }
}
$created = $false
$released = [System.Threading.Mutex]::new($true, $name, [ref]$created)
try {
    if (-not $created) { throw 'The failed scenario still owns the Windows UIA desktop.' }
    $released.ReleaseMutex()
} finally {
    $released.Dispose()
}
"""
        default_mutex = r"Local\OpenSCL4.WindowsUia"
        fixture_mutex = rf"Local\OpenSCL4.WindowsUia.Tests.{uuid4()}"
        find_running_app = "Get-Process -Name 'openscl4' -ErrorAction SilentlyContinue"
        mock_running_app = (
            "if ($env:OPENSCL4_UIA_GUARD_TEST_APP_RUNNING) { [pscustomobject]@{ Id = 12345 } }"
        )
        with tempfile.TemporaryDirectory() as directory:
            fixture = Path(directory)
            scripts = fixture / "scripts"
            scripts.mkdir()
            for name in (
                "desktop-app-check.ps1",
                "tray-panel-check.ps1",
                "tray-check-helpers.ps1",
                "desktop-session-events.ps1",
                "uia-postconditions.ps1",
            ):
                shutil.copyfile(ROOT / "scripts" / name, scripts / name)
            guard = ROOT / "scripts" / "windows-uia-guard.ps1"
            guard_source = guard.read_text(encoding="utf-8")
            self.assertEqual(1, guard_source.count(default_mutex))
            self.assertEqual(1, guard_source.count(find_running_app))
            (scripts / guard.name).write_text(
                guard_source.replace(default_mutex, fixture_mutex).replace(find_running_app, mock_running_app),
                encoding="utf-8",
            )
            self.run_ps(source.replace(default_mutex, fixture_mutex), cwd=fixture)

    @unittest.skipUnless(PWSH, "PowerShell is required for the Windows UIA script tests")
    def test_only_the_launched_process_and_winit_main_title_match(self):
        source = r"""
$ErrorActionPreference = 'Stop'
. './scripts/windows-uia-guard.ps1'
if (Set-WindowsUiaForeground ([IntPtr]::Zero) 31) {
    throw 'The focus helper accepted a zero window handle.'
}
foreach ($scenario in @(
    @{ Path = 'scripts/desktop-app-check.ps1'; Native = 'DesktopNative'; Input = { [DesktopNative]::TapKey([IntPtr]::Zero, 31, 0x09) } },
    @{ Path = 'scripts/tray-panel-check.ps1'; Native = 'TrayNative'; Input = { [TrayNative]::Key(0, 0x09) } }
)) {
    $scriptPath = $scenario.Path
    $tokens = $null
    $errors = $null
    $ast = [System.Management.Automation.Language.Parser]::ParseFile(
        (Join-Path (Get-Location) $scriptPath), [ref]$tokens, [ref]$errors)
    if ($errors) { throw ($errors -join '; ') }
    $nativeSource = $ast.Find({
        param($node)
        $node -is [System.Management.Automation.Language.StringConstantExpressionAst] -and
        $node.Value.StartsWith('using System;')
    }, $true)
    # Resolve user32 to an unavailable library even on Windows. The zero-handle rejection runs before Win32.
    Add-Type -TypeDefinition ($nativeSource.Value.Replace('user32.dll', 'OpenSCL4.Tests.UnavailableUser32.dll'))
    $native = [type]$scenario.Native
    $mainTitle = 'Settings ' + [char]0x2014 + ' OpenSCL4'
    if (-not $native::MatchesMainWindow(31, 31, 'Window Class', $mainTitle)) {
        throw "$scriptPath rejected the main window"
    }
    if ($native::MatchesMainWindow(31, 31, 'ConsoleWindowClass', $mainTitle) -or
        $native::MatchesMainWindow(31, 87, 'Window Class', $mainTitle) -or
        $native::MatchesMainWindow(31, 31, 'Window Class', 'openscl4') -or
        $native::MatchesMainWindow(31, 31, 'Window Class', 'OpenSCL4 log viewer')) {
        throw "$scriptPath accepted a console, another process, the panel or an unrelated title"
    }
    try {
        & $scenario.Input
        throw "$scriptPath did not reject keyboard input without a target"
    } catch {
        if ($_.Exception.InnerException -isnot [InvalidOperationException] -or
            $_.Exception.InnerException.Message -notlike '*not foreground*') { throw }
    }
    $launches = $ast.FindAll({
        param($node)
        $node -is [System.Management.Automation.Language.CommandAst] -and
        $node.GetCommandName() -eq 'Start-Process'
    }, $true)
    foreach ($launch in $launches) {
        if ('ArgumentList' -in $launch.CommandElements.ParameterName) {
            throw "Launch the standard desktop window without arguments: $($launch.Extent.Text)"
        }
        if ('NoNewWindow' -notin $launch.CommandElements.ParameterName) {
            throw "$scriptPath can open a console on launch"
        }
    }
}
"""
        self.run_ps(source)

    def run_ps(self, source, cwd=ROOT):
        result = subprocess.run(
            [PWSH, "-NoProfile", "-NonInteractive", "-Command", source],
            cwd=cwd,
            capture_output=True,
            text=True,
            timeout=30,
        )
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
