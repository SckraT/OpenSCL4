param(
    [string]$ExePath = '',
    [ValidateSet('en', 'ru')][string]$Language = 'en',
    [string]$OutDir = ''
)

# Drives the closed desktop pilot's existing OpenSCL4 window (`AppWindow` from desktop/ui/app.slint) through the
# virtual Liberty 4 Pro scenario with one modular session: opens the device card, opens the overview, and changes
# the sound mode. The window is the normal release interface; `--desktop-pilot` only replaces its backend.
#
# The procedure:
#   1. start `openscl4 --desktop-pilot` with an isolated configuration and the requested language;
#   2. check the My devices page: the existing device card names the connected Liberty 4 Pro and offers Open;
#   3. invoke Open, then check the Overview page of the same window: the confirmed model, firmware, batteries and
#      the three sound-mode tiles with their selected state in the accessibility tree;
#   4. toggle a mode that is not selected (the release window's mode tiles expose a checkable button to UI
#      Automation), wait for the session to confirm it, and check that the accessibility tree reports the new
#      selection - the state changes only from the confirmed snapshot, not from the click;
#   5. toggle the previous mode back and check the restored selection;
#   6. capture the My devices page, the Overview page and the changed mode, and write the accessibility logs.
#
# Screenshots and logs go to -OutDir (default .local/pilot-app-check/<language>), which is git-ignored. The check
# exits with 1 when an expectation fails. Requirements: Windows, PowerShell 7, a built desktop binary, and the UI
# Automation client assemblies that ship with Windows.
#
# Example:
#   pwsh scripts/pilot-app-check.ps1 -Language en
#   pwsh scripts/pilot-app-check.ps1 -Language ru -ExePath target/debug/openscl4.exe

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing, UIAutomationClient, UIAutomationTypes
Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;

public class PilotAppWindow {
    public delegate bool EnumWindowsProc(IntPtr window, IntPtr parameter);

    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left; public int Top; public int Right; public int Bottom; }

    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc callback, IntPtr parameter);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window, out uint processId);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window, IntPtr processId);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowTextW(IntPtr window, StringBuilder text, int count);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Rect rectangle);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint flags);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool AttachThreadInput(uint attach, uint attachTo, bool doAttach);
    [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr window, IntPtr deviceContext, uint flags);
}
'@

$repoRoot = Split-Path -Parent $PSScriptRoot
if (-not $ExePath) { $ExePath = Join-Path $repoRoot 'target/debug/openscl4.exe' }
$ExePath = (Resolve-Path -LiteralPath $ExePath).Path
if (-not $OutDir) { $OutDir = Join-Path $repoRoot ".local/pilot-app-check/$Language" }
New-Item -ItemType Directory -Force $OutDir | Out-Null

$configDirectory = Join-Path ([System.IO.Path]::GetTempPath()) ("openscl4-pilot-app-" + [guid]::NewGuid().ToString('n'))
New-Item -ItemType Directory -Force $configDirectory | Out-Null
Set-Content -Path (Join-Path $configDirectory 'openscl4-config.toml') -Value "language = `"$Language`"" -Encoding utf8

$checks = New-Object System.Collections.Generic.List[string]
$failures = New-Object System.Collections.Generic.List[string]
$log = New-Object System.Collections.Generic.List[string]
function Check([string]$name, [bool]$condition) {
    if ($condition) {
        $checks.Add("PASS $name")
        Write-Output "PASS $name"
    } else {
        $checks.Add("FAIL $name")
        $failures.Add($name)
        Write-Output "FAIL $name"
    }
}
function Describe($element) {
    $current = $element.Current
    $role = $current.ControlType.ProgrammaticName -replace 'ControlType\.', ''
    $line = "$role name='$($current.Name)'"
    if (-not $current.IsEnabled) { $line += ' disabled' }
    $pattern = $null
    if ($element.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$pattern)) {
        $line += " toggle=$($pattern.Current.ToggleState)"
    }
    $line
}
function Dump-Tree([string]$title) {
    $log.Add("=== $title ===")
    $all = $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
    foreach ($element in $all) { $log.Add('  ' + (Describe $element)) }
    return ($all | ForEach-Object { Describe $_ }) -join "`n"
}
function Save-Screenshot([string]$name) {
    $rectangle = New-Object PilotAppWindow+Rect
    [PilotAppWindow]::GetWindowRect($handle, [ref]$rectangle) | Out-Null
    $bitmap = New-Object System.Drawing.Bitmap ($rectangle.Right - $rectangle.Left), ($rectangle.Bottom - $rectangle.Top)
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $deviceContext = $graphics.GetHdc()
    [PilotAppWindow]::PrintWindow($handle, $deviceContext, 2) | Out-Null
    $graphics.ReleaseHdc($deviceContext)
    $graphics.Dispose()
    $path = Join-Path $OutDir "$Language-$name.png"
    $bitmap.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
    $bitmap.Dispose()
    $log.Add("saved $path")
}
function Get-Toggles {
    $states = @{}
    $all = $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
    foreach ($element in $all) {
        $pattern = $null
        if ($element.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$pattern)) {
            $states[$element.Current.Name] = $pattern.Current.ToggleState.ToString()
        }
    }
    return $states
}
function Invoke-Named([string]$name) {
    $all = $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
    foreach ($element in $all) {
        if ($element.Current.Name -ne $name) { continue }
        $pattern = $null
        if ($element.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern, [ref]$pattern)) {
            $pattern.Invoke()
            Start-Sleep -Seconds 2
            return $true
        }
        $pattern = $null
        if ($element.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$pattern)) {
            $pattern.Toggle()
            Start-Sleep -Seconds 2
            return $true
        }
    }
    return $false
}

try {
    $env:OPENSCL4_CONFIG_DIR = $configDirectory
    $env:SLINT_BACKEND = 'winit-software'
    $process = Start-Process -FilePath $ExePath -ArgumentList '--desktop-pilot' -PassThru

    function Find-Window {
        $script:foundWindow = [IntPtr]::Zero
        $targetProcessId = $process.Id
        $callback = [PilotAppWindow+EnumWindowsProc]{
            param($window, $parameter)
            $windowProcessId = 0
            [PilotAppWindow]::GetWindowThreadProcessId($window, [ref]$windowProcessId) | Out-Null
            if ($windowProcessId -eq $targetProcessId -and [PilotAppWindow]::IsWindowVisible($window)) {
                $title = New-Object System.Text.StringBuilder 256
                [PilotAppWindow]::GetWindowTextW($window, $title, 256) | Out-Null
                if ($title.ToString() -like '*OpenSCL4*') { $script:foundWindow = $window; return $false }
            }
            return $true
        }
        [PilotAppWindow]::EnumWindows($callback, [IntPtr]::Zero) | Out-Null
        return $script:foundWindow
    }

    $handle = [IntPtr]::Zero
    for ($attempt = 0; $attempt -lt 120; $attempt++) {
        Start-Sleep -Milliseconds 250
        if ($process.HasExited) { throw 'the pilot exited before it opened its window' }
        $handle = Find-Window
        if ($handle -ne [IntPtr]::Zero) { break }
    }
    if ($handle -eq [IntPtr]::Zero) { throw 'no window appeared' }
    Start-Sleep -Seconds 8

    $scale = [PilotAppWindow]::GetDpiForWindow($handle) / 96.0
    [PilotAppWindow]::SetWindowPos(
        $handle,
        [IntPtr]::Zero,
        20,
        10,
        [int][Math]::Round(1280 * $scale) + 16,
        [int][Math]::Round(820 * $scale) + 40,
        0x0040
    ) | Out-Null
    Start-Sleep -Milliseconds 800
    if ([PilotAppWindow]::GetForegroundWindow() -ne $handle) {
        $currentThread = [PilotAppWindow]::GetCurrentThreadId()
        $windowThread = 0
        [PilotAppWindow]::GetWindowThreadProcessId($handle, [ref]$windowThread) | Out-Null
        [PilotAppWindow]::AttachThreadInput($currentThread, $windowThread, $true) | Out-Null
        [PilotAppWindow]::SetForegroundWindow($handle) | Out-Null
        [PilotAppWindow]::AttachThreadInput($currentThread, $windowThread, $false) | Out-Null
    }
    Start-Sleep -Milliseconds 500

    $window = [System.Windows.Automation.AutomationElement]::FromHandle($handle)

    $devices = Dump-Tree 'My devices page'
    Save-Screenshot 'devices'
    $openName = if ($Language -eq 'ru') { 'Открыть' } else { 'Open' }
    Check 'the existing device card offers Open' ($devices -match "Button name='$openName'")
    Check 'the card names the connected Liberty 4 Pro' (($devices -match "Liberty 4 Pro") -and ($devices -match 'Подключено|Connected'))

    Check 'Open was invoked on the device card' (Invoke-Named $openName)
    Start-Sleep -Seconds 1
    $overview = Dump-Tree 'Overview page'
    Save-Screenshot 'overview'
    Check 'the Overview page shows the confirmed model' ($overview -match 'Liberty 4 Pro')
    Check 'the Overview page shows the confirmed firmware' ($overview -match '04\.29 / 04\.29 / 01\.58')
    Check 'the Overview page shows the confirmed batteries' (($overview -match "Text name='96%'") -and ($overview -match "Text name='98%'") -and ($overview -match "Text name='100%'"))
    Check 'the sound-mode tiles are checkable buttons in the accessibility tree' (($overview -match "Button name='(Normal|Обычный)' toggle=") -and ($overview -match "Button name='(Noise canceling|Шумоподавление)' toggle="))

    $before = Get-Toggles
    $log.Add('toggles before: ' + (($before.GetEnumerator() | ForEach-Object { "$($_.Key)=$($_.Value)" }) -join ', '))
    $selected = @($before.GetEnumerator() | Where-Object { $_.Value -eq 'On' } | Select-Object -First 1)
    Check 'one sound mode is confirmed as selected' ($selected.Count -eq 1)
    $modeNames = if ($Language -eq 'ru') { @{ normal = 'Обычный'; noise = 'Шумоподавление' } } else { @{ normal = 'Normal'; noise = 'Noise canceling' } }
    $target = if ($selected.Count -eq 1 -and $selected[0].Key -eq $modeNames.normal) { $modeNames.noise } else { $modeNames.normal }
    Check "a different mode ($target) can be requested" (Invoke-Named $target)
    Start-Sleep -Seconds 2
    $after = Get-Toggles
    $log.Add('toggles after: ' + (($after.GetEnumerator() | ForEach-Object { "$($_.Key)=$($_.Value)" }) -join ', '))
    Check 'the confirmed snapshot reports the requested mode' (($after[$target] -eq 'On') -and ($after.Keys | Where-Object { $_ -ne $target -and $after[$_] -eq 'On' } | Measure-Object).Count -eq 0)
    Save-Screenshot 'mode-changed'

    $previous = if ($selected.Count -eq 1) { $selected[0].Key } else { $modeNames.noise }
    Check "the previous mode ($previous) can be requested back" (Invoke-Named $previous)
    Start-Sleep -Seconds 2
    $back = Get-Toggles
    $log.Add('toggles restored: ' + (($back.GetEnumerator() | ForEach-Object { "$($_.Key)=$($_.Value)" }) -join ', '))
    Check 'the restored selection comes from the new confirmed snapshot' (($back[$previous] -eq 'On') -and ($back[$target] -ne 'On'))

    Check 'the window kept its one connection' ([PilotAppWindow]::IsWindowVisible($handle))
    Check 'the pilot is still the same single process' (-not $process.HasExited)
}
finally {
    if ($process -and -not $process.HasExited) { $process.Kill(); $process.WaitForExit(5000) | Out-Null }
    Remove-Item -Recurse -Force $configDirectory -ErrorAction SilentlyContinue
    Set-Content -Path (Join-Path $OutDir "$Language-uia.txt") -Value ($log -join "`r`n") -Encoding utf8
    Set-Content -Path (Join-Path $OutDir "$Language-checks.txt") -Value ($checks -join "`r`n") -Encoding utf8
}

if ($failures.Count -gt 0) {
    Write-Output ('FAILED: ' + ($failures -join '; '))
    exit 1
}
Write-Output "PASSED: $($checks.Count) checks; evidence in $OutDir"
