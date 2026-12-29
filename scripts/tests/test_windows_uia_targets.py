import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from uuid import uuid4


ROOT = Path(__file__).resolve().parents[2]
PWSH = shutil.which("pwsh")


class WindowsUiaTargetTests(unittest.TestCase):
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
    foreach ($scenario in 'scripts/pilot-app-check.ps1', 'scripts/tray-panel-check.ps1') {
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
                "pilot-app-check.ps1",
                "tray-panel-check.ps1",
                "tray-check-helpers.ps1",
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
foreach ($scriptPath in 'scripts/pilot-app-check.ps1', 'scripts/tray-panel-check.ps1') {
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
    $native = if ($scriptPath -like '*pilot*') { [PilotApp] } else { [TrayNative] }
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
        if ($scriptPath -like '*pilot*') { $native::TapKey([IntPtr]::Zero, 31, 0x09) }
        else { $native::Key(0, 0x09) }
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
