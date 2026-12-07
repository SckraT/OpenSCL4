param(
    [string]$ExePath = '',
    [ValidateSet('en', 'ru')][string]$Language = 'en',
    [string]$OutDir = '',
    [int]$SettleSeconds = 6
)

# Drives the closed desktop pilot (openscl4 --desktop-pilot) through the virtual Liberty 4 Pro scenario with the
# keyboard only, checks the accessibility tree, and captures the evidence screenshots for ticket #272.
#
# The procedure, in order:
#   1. start the pilot with an isolated configuration directory and the requested language;
#   2. check the accessibility tree: the device group, the mode buttons with their toggle states, the ten band
#      sliders, and the profile/preset text fields are present and enabled;
#   3. Tab to the Normal mode tile and Enter, then to Noise canceling and Enter: the accessibility tree must show
#      the confirmed mode and the "Applied" result;
#   4. Tab to band 3 and press Up three times: the Band 3 slider must report range 3, with the focus kept across
#      the live writes; click near the top of band 1's control: the Band 1 slider must report the maximum gain;
#   5. Tab to the profile name field, type "Ticket 272", Tab to Save profile and Enter: a row named
#      "Apply: Ticket 272" must appear with "Profile saved";
#   6. Tab to the preset name field, type "Preset 272", Tab to Create preset and Enter, then apply the preset row:
#      the preset row must carry "Applied";
#   7. Shift+Tab reaches Close (a library apply rebuilds the rows and restarts the Tab chain), Enter exits the
#      pilot; the check waits for the process to end.
#
# Screenshots and the accessibility log are written to -OutDir (default .local/pilot-ui-check/<language>), which is
# git-ignored. The check exits with 1 when an expectation fails, so it can be run before a release.
#
# Requirements: Windows, PowerShell 7, a debug or release build of the desktop crate (cargo build -p
# openscq30-desktop), and the UI Automation client assemblies that ship with Windows.
#
# Example:
#   pwsh scripts/pilot-ui-check.ps1 -Language en
#   pwsh scripts/pilot-ui-check.ps1 -Language ru -ExePath target/debug/openscl4.exe

$ErrorActionPreference = 'Stop'

Add-Type -AssemblyName System.Drawing, System.Windows.Forms, UIAutomationClient, UIAutomationTypes
Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;

public class PilotUi {
    public delegate bool EnumWindowsProc(IntPtr window, IntPtr parameter);

    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left; public int Top; public int Right; public int Bottom; }

    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc callback, IntPtr parameter);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window, out uint processId);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window, IntPtr processId);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowTextW(IntPtr window, StringBuilder text, int count);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Rect rectangle);
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr window, out Rect rectangle);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint flags);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr window, int command);
    [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr window);
    [DllImport("user32.dll")] public static extern bool AttachThreadInput(uint attach, uint attachTo, bool doAttach);
    [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, int dx, int dy, int data, UIntPtr extra);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr window, IntPtr deviceContext, uint flags);
}
'@

$repoRoot = Split-Path -Parent $PSScriptRoot
if (-not $ExePath) { $ExePath = Join-Path $repoRoot 'target/debug/openscl4.exe' }
$ExePath = (Resolve-Path -LiteralPath $ExePath).Path
if (-not $OutDir) { $OutDir = Join-Path $repoRoot ".local/pilot-ui-check/$Language" }
New-Item -ItemType Directory -Force $OutDir | Out-Null

$configDirectory = Join-Path ([System.IO.Path]::GetTempPath()) ("openscl4-pilot-ui-check-" + [guid]::NewGuid().ToString('n'))
New-Item -ItemType Directory -Force $configDirectory | Out-Null
Set-Content -Path (Join-Path $configDirectory 'openscl4-config.toml') -Value "language = `"$Language`"" -Encoding utf8

$evidence = [ordered]@{}
$checks = New-Object System.Collections.Generic.List[string]
$failures = New-Object System.Collections.Generic.List[string]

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

function Save-Evidence([string]$path, $value) { Set-Content -Path $path -Value $value -Encoding utf8 }

try {
    $env:OPENSCL4_CONFIG_DIR = $configDirectory
    $env:SLINT_BACKEND = 'winit-software'
    $process = Start-Process -FilePath $ExePath -ArgumentList '--desktop-pilot' -PassThru

    function Find-PilotWindow {
        $script:foundWindow = [IntPtr]::Zero
        $targetProcessId = $process.Id
        $callback = [PilotUi+EnumWindowsProc]{
            param($window, $parameter)
            $windowProcessId = 0
            [PilotUi]::GetWindowThreadProcessId($window, [ref]$windowProcessId) | Out-Null
            if ($windowProcessId -eq $targetProcessId -and [PilotUi]::IsWindowVisible($window)) {
                $title = New-Object System.Text.StringBuilder 256
                [PilotUi]::GetWindowTextW($window, $title, 256) | Out-Null
                if ($title.ToString() -like 'OpenSCL4*') { $script:foundWindow = $window; return $false }
            }
            return $true
        }
        [PilotUi]::EnumWindows($callback, [IntPtr]::Zero) | Out-Null
        return $script:foundWindow
    }

    $handle = [IntPtr]::Zero
    for ($attempt = 0; $attempt -lt 160; $attempt++) {
        Start-Sleep -Milliseconds 250
        if ($process.HasExited) { throw 'the pilot exited before it opened its window' }
        $handle = Find-PilotWindow
        if ($handle -ne [IntPtr]::Zero) { break }
    }
    if ($handle -eq [IntPtr]::Zero) { throw 'no pilot window appeared' }
    Start-Sleep -Seconds $SettleSeconds

    # Size the window to the logical size the screenshots in #272 use (520x760); the system scale is kept.
    $scale = [PilotUi]::GetDpiForWindow($handle) / 96.0
    $frame = New-Object PilotUi+Rect
    $client = New-Object PilotUi+Rect
    [PilotUi]::GetWindowRect($handle, [ref]$frame) | Out-Null
    [PilotUi]::GetClientRect($handle, [ref]$client) | Out-Null
    $frameWidth = ($frame.Right - $frame.Left) - ($client.Right - $client.Left)
    $frameHeight = ($frame.Bottom - $frame.Top) - ($client.Bottom - $client.Top)
    $width = [int][Math]::Round(520 * $scale) + $frameWidth
    $height = [int][Math]::Round(760 * $scale) + $frameHeight
    [PilotUi]::SetWindowPos($handle, [IntPtr]::Zero, 40, 10, $width, $height, 0x0040) | Out-Null
    Start-Sleep -Milliseconds 800

    # The window of a process started by a script does not always own the foreground: attach to its thread and
    # retry through the shell until it does, because Tab and Enter would otherwise go to the invoking terminal.
    # Windows refuses the foreground to a process that did not receive the last input. A synthetic Alt press plus
    # AttachThreadInput is the documented workaround; without it Tab and Enter go to the terminal that started the
    # script and the pilot never sees a key.
    [PilotUi]::keybd_event(0x12, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 100
    for ($attempt = 0; $attempt -lt 5; $attempt++) {
        if ([PilotUi]::GetForegroundWindow() -eq $handle) { break }
        $currentThread = [PilotUi]::GetCurrentThreadId()
        $windowThread = 0
        [PilotUi]::GetWindowThreadProcessId($handle, [ref]$windowThread) | Out-Null
        [PilotUi]::AttachThreadInput($currentThread, $windowThread, $true) | Out-Null
        [PilotUi]::ShowWindow($handle, 9) | Out-Null
        [PilotUi]::BringWindowToTop($handle) | Out-Null
        [PilotUi]::SetForegroundWindow($handle) | Out-Null
        [PilotUi]::AttachThreadInput($currentThread, $windowThread, $false) | Out-Null
        if ([PilotUi]::GetForegroundWindow() -ne $handle) {
            (New-Object -ComObject WScript.Shell).AppActivate($process.Id) | Out-Null
        }
        Start-Sleep -Milliseconds 500
    }
    [PilotUi]::keybd_event(0x12, 0, 2, [UIntPtr]::Zero)
    if ([PilotUi]::GetForegroundWindow() -ne $handle) { throw 'could not bring the pilot window to the foreground' }

    $window = [System.Windows.Automation.AutomationElement]::FromHandle($handle)

    function Get-Tree {
        $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition) |
            ForEach-Object {
                $current = $_.Current
                $role = $current.ControlType.ProgrammaticName -replace 'ControlType\.', ''
                $line = "$role name='$($current.Name)'"
                if (-not $current.IsEnabled) { $line += ' disabled' }
                $pattern = $null
                if ($_.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$pattern)) {
                    $line += " toggle=$($pattern.Current.ToggleState)"
                }
                $pattern = $null
                if ($_.TryGetCurrentPattern([System.Windows.Automation.RangeValuePattern]::Pattern, [ref]$pattern)) {
                    $line += " range=$($pattern.Current.Value)"
                }
                $line
            }
    }
    function Get-SliderRange([string]$namePattern) {
        $all = $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
        foreach ($element in $all) {
            if ($element.Current.ControlType -eq [System.Windows.Automation.ControlType]::Slider -and $element.Current.Name -match $namePattern) {
                $pattern = $null
                if ($element.TryGetCurrentPattern([System.Windows.Automation.RangeValuePattern]::Pattern, [ref]$pattern)) {
                    return $pattern.Current.Value
                }
            }
        }
        return $null
    }
    function Send-Key([int]$virtualKey) {
        [PilotUi]::keybd_event([byte]$virtualKey, 0, 0, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 70
        [PilotUi]::keybd_event([byte]$virtualKey, 0, 2, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 180
    }
    function Send-Tabs([int]$count) { for ($index = 0; $index -lt $count; $index++) { Send-Key 0x09 } }
    function Send-ShiftTab {
        [PilotUi]::keybd_event(0x10, 0, 0, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 60
        [PilotUi]::keybd_event(0x09, 0, 0, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 70
        [PilotUi]::keybd_event(0x09, 0, 2, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 120
        [PilotUi]::keybd_event(0x10, 0, 2, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 180
    }
    function Send-Unicode([string]$text) {
        # KEYEVENTF_UNICODE type independent of the active keyboard layout, so the same name is typed on a Russian
        # and an English layout.
        foreach ($character in $text.ToCharArray()) {
            $code = [uint16][char]$character
            [PilotUi]::keybd_event(0, [byte]$code, 0x0004, [UIntPtr]::Zero)
            Start-Sleep -Milliseconds 15
            [PilotUi]::keybd_event(0, [byte]$code, 0x0006, [UIntPtr]::Zero)
            Start-Sleep -Milliseconds 35
        }
        Start-Sleep -Milliseconds 400
    }
    function Scroll-Down([int]$ticks) {
        $cursor = New-Object PilotUi+Rect
        [PilotUi]::GetWindowRect($handle, [ref]$cursor) | Out-Null
        [PilotUi]::SetCursorPos($cursor.Left + [int][Math]::Round(150 * $scale), $cursor.Top + [int][Math]::Round(400 * $scale)) | Out-Null
        Start-Sleep -Milliseconds 150
        for ($index = 0; $index -lt $ticks; $index++) {
            [PilotUi]::mouse_event(0x0800, 0, 0, -120, [UIntPtr]::Zero)
            Start-Sleep -Milliseconds 80
        }
        Start-Sleep -Milliseconds 500
    }
    function Save-Screenshot([string]$name) {
        $rectangle = New-Object PilotUi+Rect
        [PilotUi]::GetWindowRect($handle, [ref]$rectangle) | Out-Null
        $bitmap = New-Object System.Drawing.Bitmap ($rectangle.Right - $rectangle.Left), ($rectangle.Bottom - $rectangle.Top)
        $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
        $deviceContext = $graphics.GetHdc()
        [PilotUi]::PrintWindow($handle, $deviceContext, 2) | Out-Null
        $graphics.ReleaseHdc($deviceContext)
        $graphics.Dispose()
        $path = Join-Path $OutDir "$Language-$name.png"
        $bitmap.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
        $bitmap.Dispose()
        return $path
    }

    $tree = Get-Tree
    Save-Evidence (Join-Path $OutDir "$Language-uia-initial.txt") $tree
    $treeText = $tree -join "`n"
    Check 'device card group has an accessible name' ($treeText -match "Group name='A3954 · Connected'|Group name='A3954 · Подключено'")
    Check 'mode tiles are named buttons with a toggle state' (($treeText -match "Button name='(Normal|Обычный)'.*toggle=") -and ($treeText -match "Button name='(Noise canceling|Шумоподавление)'.*toggle="))


    # Mode change by keyboard.
    Send-Tabs 3
    Send-Key 0x0D
    Start-Sleep -Seconds 3
    $modeNormal = (Get-Tree) -join "`n"
    Save-Evidence (Join-Path $OutDir "$Language-uia-mode-normal.txt") $modeNormal
    Save-Screenshot 'mode-normal' | Out-Null
    Check 'Normal mode chosen by keyboard is confirmed' (($modeNormal -match "Button name='(Normal|Обычный)'.*toggle=On") -and ($modeNormal -match 'Applied|Применено'))
    Send-Key 0x09
    Send-Key 0x0D
    Start-Sleep -Seconds 3

    # Equalizer: three arrow steps on band 3, then a click near the top of band 1.
    Send-Tabs 4
    Send-Key 0x26
    Send-Key 0x26
    Send-Key 0x26
    Start-Sleep -Seconds 2
    $bandThree = Get-SliderRange 'Band 3|Полоса 3'
    Check 'band 3 raised by three keyboard steps' ($bandThree -eq 3)
    Save-Screenshot 'eq-raised' | Out-Null

    $windowRectangle = New-Object PilotUi+Rect
    [PilotUi]::GetWindowRect($handle, [ref]$windowRectangle) | Out-Null
    [PilotUi]::SetCursorPos($windowRectangle.Left + [int][Math]::Round(83 * $scale), $windowRectangle.Top + [int][Math]::Round(640 * $scale)) | Out-Null
    Start-Sleep -Milliseconds 300
    [PilotUi]::mouse_event(0x0002, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 100
    [PilotUi]::mouse_event(0x0004, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Seconds 2
    $bandOne = Get-SliderRange 'Band 1|Полоса 1'
    Check 'click near the top of band 1 selects the maximum gain' ($bandOne -eq 134)
    Save-Screenshot 'eq-clicked' | Out-Null

    # Library: the empty name fields leave Save profile and Create preset disabled; capture that state first.
    Scroll-Down 10
    $libraryIdle = (Get-Tree) -join "`n"
    Save-Evidence (Join-Path $OutDir "$Language-uia-library-idle.txt") $libraryIdle
    Save-Screenshot 'library-idle' | Out-Null
    Check 'Save profile and Create preset stay disabled until a name is typed' (($libraryIdle -match "Button name='(Save profile|Сохранить профиль)' disabled") -and ($libraryIdle -match "Button name='(Create preset|Создать пресет)' disabled"))
    Check 'ten equalizer band sliders are exposed to accessibility' ((([regex]::Matches($libraryIdle, "Slider name='(Band|Полоса) ")).Count) -eq 10)

    # Library: profile saved and preset created and applied by keyboard.
    Send-Tabs 11
    Send-Unicode 'Ticket 272'
    Send-Key 0x09
    Send-Key 0x0D
    Start-Sleep -Seconds 3
    Scroll-Down 5
    $library = (Get-Tree) -join "`n"
    Save-Evidence (Join-Path $OutDir "$Language-uia-library.txt") $library
    Save-Screenshot 'library' | Out-Null
    Check 'profile saved by keyboard' (($library -match "Button name='(Apply|Применить): Ticket 272'") -and ($library -match 'Profile saved|Профиль сохранён'))

    Send-Key 0x09
    Send-Key 0x09
    Send-Unicode 'Preset 272'
    Send-Key 0x09
    Send-Key 0x0D
    Start-Sleep -Seconds 3
    Scroll-Down 2
    $presetCreated = (Get-Tree) -join "`n"
    Save-Evidence (Join-Path $OutDir "$Language-uia-preset-created.txt") $presetCreated
    Save-Screenshot 'preset-created' | Out-Null
    Check 'preset created by keyboard' ($presetCreated -match "Button name='(Apply|Применить): Preset 272'")
    Check 'both name fields are exposed to accessibility' (($presetCreated -match "Edit name='(Enter a profile name\.|Введите название профиля\.)'") -and ($presetCreated -match "Edit name='(Enter a preset name\.|Введите название пресета\.)'"))

    Send-Key 0x09
    Send-Key 0x0D
    Start-Sleep -Seconds 3
    $presetApplied = (Get-Tree) -join "`n"
    Save-Evidence (Join-Path $OutDir "$Language-uia-preset-applied.txt") $presetApplied
    Save-Screenshot 'preset-applied' | Out-Null
    Check 'preset row shows the applied mark' (($presetApplied -match 'Text name=''Applied''|Text name=''Применено''') -and ($presetApplied -match "Button name='(Apply|Применить): Preset 272'"))

    # Close with the keyboard. A library apply rebuilds the rows and restarts the Tab chain, so the previous
    # focusable item is the last stop, Close.
    Send-ShiftTab
    Save-Screenshot 'close-focused' | Out-Null
    Send-Key 0x0D
    $closed = $process.WaitForExit(10000)
    Check 'Close exits the pilot' $closed
    Save-Evidence (Join-Path $OutDir "$Language-uia-close.txt") "closed=$closed"
}
finally {
    if ($process -and -not $process.HasExited) { $process.Kill(); $process.WaitForExit(5000) | Out-Null }
    Remove-Item -Recurse -Force $configDirectory -ErrorAction SilentlyContinue
    Save-Evidence (Join-Path $OutDir "$Language-checks.txt") ($checks -join "`r`n")
}

if ($failures.Count -gt 0) {
    Write-Output ("FAILED: " + ($failures -join '; '))
    exit 1
}
Write-Output "PASSED: $($checks.Count) checks; evidence in $OutDir"
