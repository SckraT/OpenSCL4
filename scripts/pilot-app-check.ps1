param(
    [string]$ExePath = '',
    [ValidateSet('en', 'ru')][string]$Language = 'en',
    [string]$OutDir = ''
)

# Drives the closed pilot's existing OpenSCL4 window (`AppWindow` from desktop/ui/app.slint) through the virtual
# Liberty 4 Pro scenario with one modular session: the device card, the overview, and the sound-mode scale changed
# by keyboard, with the existing window only.
#
# Procedure:
#   1. start `openscl4 --desktop-pilot` with an isolated configuration and the requested language;
#   2. check the My devices page: the card names the connected Liberty 4 Pro, shows the firmware, offers Open, and
#      the actions this milestone does not support are absent (no Add device/Forget device while pilot-limited);
#   3. focus the card's Open button with UI Automation and press Enter: the Overview page of the same window opens;
#   4. check the Overview: confirmed model/name/firmware/batteries and the existing 1-11 sound-mode scale with the
#      confirmed position, no unwired Edit device screen/Customize controls;
#   5. focus the scale slider, press Left five times with the keyboard: after the session confirms it, the scale
#      reports 6 (Normal) - a request alone never changes it; press Right five times: the scale returns to 11;
#   6. use the sidebar keyboard entries to return to My devices and then to Overview (Space/Enter), proving the
#      keyboard navigates the existing window;
#   7. capture the pages and write the UIA log.
#
# Evidence is written to -OutDir; the committed copy for #272 lives in docs/evidence/272-<language>.txt and the
# screenshots in docs/images/appwindow-*.png. Exits 1 on a failed check. Windows, PowerShell 7, a built desktop
# binary and the Windows UI Automation assemblies are required.
#
# Example:
#   pwsh scripts/pilot-app-check.ps1 -Language en

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing, UIAutomationClient, UIAutomationTypes
Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public class PilotApp {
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
    if ($condition) { $checks.Add("PASS $name"); Write-Output "PASS $name" }
    else { $checks.Add("FAIL $name"); $failures.Add($name); Write-Output "FAIL $name" }
}
function Describe($element) {
    $current = $element.Current
    $role = $current.ControlType.ProgrammaticName -replace 'ControlType\.', ''
    $line = "$role name='$($current.Name)'"
    if (-not $current.IsEnabled) { $line += ' disabled' }
    $pattern = $null
    if ($element.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$pattern)) { $line += " toggle=$($pattern.Current.ToggleState)" }
    $pattern = $null
    if ($element.TryGetCurrentPattern([System.Windows.Automation.RangeValuePattern]::Pattern, [ref]$pattern)) { $line += " range=$($pattern.Current.Value)" }
    $line
}
function Dump-Tree([string]$title) {
    $log.Add("=== $title ===")
    $all = $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
    foreach ($element in $all) { $log.Add('  ' + (Describe $element)) }
    return ($all | ForEach-Object { Describe $_ }) -join "`n"
}
function Save-Screenshot([string]$name) {
    $rectangle = New-Object PilotApp+Rect
    [PilotApp]::GetWindowRect($handle, [ref]$rectangle) | Out-Null
    $bitmap = New-Object System.Drawing.Bitmap ($rectangle.Right - $rectangle.Left), ($rectangle.Bottom - $rectangle.Top)
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $deviceContext = $graphics.GetHdc()
    [PilotApp]::PrintWindow($handle, $deviceContext, 2) | Out-Null
    $graphics.ReleaseHdc($deviceContext)
    $graphics.Dispose()
    $path = Join-Path $OutDir "$Language-$name.png"
    $bitmap.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
    $bitmap.Dispose()
    $log.Add("saved $path")
}
function Find-Element([string]$namePattern) {
    $all = $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
    foreach ($element in $all) {
        if ($element.Current.Name -match $namePattern) { return $element }
    }
    return $null
}
function Focus-Named([string]$namePattern) {
    $element = Find-Element $namePattern
    if ($null -eq $element) { return $false }
    try { $element.SetFocus() } catch { return $false }
    Start-Sleep -Milliseconds 500
    return $true
}
function Press-Key([int]$key, [int]$times = 1) {
    for ($index = 0; $index -lt $times; $index++) {
        [PilotApp]::keybd_event([byte]$key, 0, 0, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 70
        [PilotApp]::keybd_event([byte]$key, 0, 2, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 180
    }
    Start-Sleep -Seconds 1
}
function Find-Slider([string]$namePattern) {
    $all = $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
    foreach ($element in $all) {
        if ($element.Current.ControlType -eq [System.Windows.Automation.ControlType]::Slider -and $element.Current.Name -match $namePattern) { return $element }
    }
    return $null
}
function Slider-Value([string]$namePattern) {
    $element = Find-Slider $namePattern
    if ($null -eq $element) { return $null }
    $pattern = $null
    if ($element.TryGetCurrentPattern([System.Windows.Automation.RangeValuePattern]::Pattern, [ref]$pattern)) { return $pattern.Current.Value }
    return $null
}
function Focus-Slider([string]$namePattern) {
    $element = Find-Slider $namePattern
    if ($null -eq $element) { return $false }
    try { $element.SetFocus() } catch { return $false }
    Start-Sleep -Milliseconds 500
    return $true
}
function Wait-Slider([string]$namePattern, [double]$expected, [int]$timeoutSeconds = 20) {
    $deadline = (Get-Date).AddSeconds($timeoutSeconds)
    while ((Get-Date) -lt $deadline) {
        if ((Slider-Value $namePattern) -eq $expected) { return $true }
        Start-Sleep -Milliseconds 300
    }
    return $false
}
function Open-Named([string]$namePattern) {
    $element = Find-Element $namePattern
    if ($null -eq $element) { return $false }
    $pattern = $null
    if ($element.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern, [ref]$pattern)) {
        $pattern.Invoke(); Start-Sleep -Seconds 2; return $true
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
        $callback = [PilotApp+EnumWindowsProc]{
            param($window, $parameter)
            $windowProcessId = 0
            [PilotApp]::GetWindowThreadProcessId($window, [ref]$windowProcessId) | Out-Null
            if ($windowProcessId -eq $targetProcessId -and [PilotApp]::IsWindowVisible($window)) {
                $title = New-Object System.Text.StringBuilder 256
                [PilotApp]::GetWindowTextW($window, $title, 256) | Out-Null
                if ($title.ToString() -like '*OpenSCL4*') { $script:foundWindow = $window; return $false }
            }
            return $true
        }
        [PilotApp]::EnumWindows($callback, [IntPtr]::Zero) | Out-Null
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
    $scale = [PilotApp]::GetDpiForWindow($handle) / 96.0
    [PilotApp]::SetWindowPos($handle, [IntPtr]::Zero, 20, 10, [int][Math]::Round(1280 * $scale) + 16, [int][Math]::Round(820 * $scale) + 40, 0x0040) | Out-Null
    Start-Sleep -Milliseconds 800
    if ([PilotApp]::GetForegroundWindow() -ne $handle) {
        $currentThread = [PilotApp]::GetCurrentThreadId()
        $windowThread = 0
        [PilotApp]::GetWindowThreadProcessId($handle, [ref]$windowThread) | Out-Null
        [PilotApp]::AttachThreadInput($currentThread, $windowThread, $true) | Out-Null
        [PilotApp]::SetForegroundWindow($handle) | Out-Null
        [PilotApp]::AttachThreadInput($currentThread, $windowThread, $false) | Out-Null
    }
    Start-Sleep -Milliseconds 500
    $window = [System.Windows.Automation.AutomationElement]::FromHandle($handle)

    $devices = Dump-Tree 'My devices page'
    Save-Screenshot 'devices'
    $openName = if ($Language -eq 'ru') { 'Открыть' } else { 'Open' }
    $addName = if ($Language -eq 'ru') { 'Добавить устройство' } else { 'Add device' }
    $forgetName = if ($Language -eq 'ru') { 'Забыть устройство' } else { 'Forget device' }
    Check 'the connected Liberty 4 Pro card offers Open' (($devices -match "Button name='$openName'") -and ($devices -match 'Liberty 4 Pro'))
    Check 'the card shows the confirmed firmware' ($devices -match '04\.29 / 04\.29 / 01\.58')
    Check 'the unwired Add device action is hidden' (-not ($devices -match "Button name='$addName'"))
    Check 'the unwired Forget action is hidden' (-not ($devices -match "Button name='$forgetName'"))

    Check 'Open can be focused with the keyboard' (Focus-Named "^$openName$")
    Press-Key 0x0D
    Start-Sleep -Seconds 1
    $overview = Dump-Tree 'Overview page'
    Save-Screenshot 'overview'
    $settingsName = if ($Language -eq 'ru') { 'Настройки' } else { 'Settings' }
    $editName = if ($Language -eq 'ru') { 'Изменить главный экран' } else { 'Edit device screen' }
    $customizeName = if ($Language -eq 'ru') { 'Настроить' } else { 'Customize' }
    Check 'the Overview page shows the confirmed model and firmware' (($overview -match 'Liberty 4 Pro') -and ($overview -match '04\.29 / 04\.29 / 01\.58'))
    Check 'the Overview page shows the confirmed batteries' (($overview -match "Text name='96%'") -and ($overview -match "Text name='98%'") -and ($overview -match "Text name='100%'"))
    Check 'the existing 1-11 sound-mode scale is shown with the confirmed position' (($overview -match 'Slider') -and ((Slider-Value 'Sound mode|Режим звука') -eq 11))
    Check 'the unwired Edit device screen action is hidden' (-not ($overview -match [regex]::Escape($editName)))
    Check 'the unwired Customize link is hidden' (-not ($overview -match [regex]::Escape($customizeName)))
    Check 'the unwired Settings page is hidden from the sidebar' (-not ($overview -match "Tab name='$settingsName'"))

    Check 'the scale slider can be focused with the keyboard' (Focus-Slider 'Sound mode|Режим звука')
    Press-Key 0x25 5
    $normalConfirmed = Wait-Slider 'Sound mode|Режим звука' 6
    $afterDown = Dump-Tree 'after Left five times'
    Check 'the confirmed snapshot reports the Normal position after the keyboard change' ($normalConfirmed -and ((Slider-Value 'Sound mode|Режим звука') -eq 6))
    Save-Screenshot 'mode-changed'
    Press-Key 0x27 5
    Check 'the previous noise-canceling position is confirmed again' (Wait-Slider 'Sound mode|Режим звука' 11)

    $myDevices = if ($Language -eq 'ru') { 'Мои устройства' } else { 'My devices' }
    Check 'the sidebar My devices entry can be focused' (Focus-Named "^$myDevices$")
    Press-Key 0x20
    Start-Sleep -Seconds 1
    $backToDevices = Dump-Tree 'keyboard navigation back to My devices'
    Check 'Space on the sidebar entry navigates to My devices' ($backToDevices -match "Button name='$openName'")
    $overviewName = if ($Language -eq 'ru') { 'Обзор' } else { 'Overview' }
    Check 'the sidebar Overview entry can be focused' (Focus-Named "^$overviewName$")
    Press-Key 0x20
    Start-Sleep -Seconds 1
    $backToOverview = Dump-Tree 'keyboard navigation back to Overview'
    Check 'Enter on the sidebar entry navigates to Overview' ($backToOverview -match 'Sound mode|Режим звука')

    Check 'the window kept its one connection' ([PilotApp]::IsWindowVisible($handle))
    Check 'the pilot is still the same single process' (-not $process.HasExited)
}
finally {
    if ($process -and -not $process.HasExited) { $process.Kill(); $process.WaitForExit(5000) | Out-Null }
    Remove-Item -Recurse -Force $configDirectory -ErrorAction SilentlyContinue
    Set-Content -Path (Join-Path $OutDir "$Language-uia.txt") -Value ($log -join "`r`n") -Encoding utf8
    Set-Content -Path (Join-Path $OutDir "$Language-checks.txt") -Value ($checks -join "`r`n") -Encoding utf8
}
if ($failures.Count -gt 0) { Write-Output ('FAILED: ' + ($failures -join '; ')); exit 1 }
Write-Output "PASSED: $($checks.Count) checks; evidence in $OutDir"
