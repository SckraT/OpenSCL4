param(
    [string]$ExePath = '',
    [ValidateSet('en', 'ru')][string]$Language = 'en',
    [ValidateSet('light', 'dark')][string]$Theme = 'light',
    [ValidateSet('release', 'pilot')][string]$Mode = 'release',
    [ValidateSet('A3954', 'A3062', 'A3949')][string]$Device = 'A3954',
    [string]$EvidenceSet = '446',
    [string]$OutDir = '',
    [ValidateSet('panel', 'menu')][string]$EndWith = '',
    [ValidateSet('100', '110', '125')][string]$ContentScale = '100',
    [ValidateSet('tray', 'fault')][string]$Scenario = 'tray',
    [ValidateSet('virtual', 'virtual-one-earbud', 'virtual-fault')][string]$PilotOpener = 'virtual',
    [string]$FaultDir = ''
)

# Both launches use the modular window and debug virtual responder. Release exercises no arguments,
# pilot checks the compatibility flag. The scenario creates a quick preset through the main window where the
# model supports it, hides the main window into the notification area, and finds and clicks the real Windows tray
# icon with Win32 mouse input. The panel is then read through UI Automation (states, accessible names, geometry),
# driven with the real keyboard and mouse (Tab, Space, Enter, Escape, outside click, Open, Quit), and its native
# right-click menu is read from its real `#32768` popup window with the Win32 menu API (the popup exposes no UIA
# children on this Windows build). No app callback, direct process termination or fabricated state is used for a
# tray action; the documented W7 debug opener/session seams supply only the virtual device, its one-earbud variant
# or the deterministic link fault (fault directory `drop`/`recover` files). The focused `-Scenario fault` run checks
# the live Reconnecting/disabled -> recover -> Connected sequence on the same pilot session.
#
# Examples:
#   pwsh scripts/tray-panel-check.ps1 -Mode release -Language en -Theme light -ExePath <build>/debug/openscl4.exe
#   pwsh scripts/tray-panel-check.ps1 -Mode pilot -Language ru -Theme dark -ExePath <build>/debug/openscl4.exe
#   pwsh scripts/tray-panel-check.ps1 -Mode pilot -Device A3062 -Language en -Theme light -EndWith panel
#   pwsh scripts/tray-panel-check.ps1 -Mode pilot -Device A3949 -Language ru -Theme dark -EndWith panel
#   pwsh scripts/tray-panel-check.ps1 -Mode pilot -Device A3949 -PilotOpener virtual-one-earbud -Language en -Theme light -EndWith panel
#   pwsh scripts/tray-panel-check.ps1 -Mode pilot -Scenario fault -PilotOpener virtual-fault -Language en -Theme light
#
# Evidence is written to -OutDir. With `-EvidenceSet 446` the logs are named
# `446-tray-<mode>[-<device>][-one-earbud|-fault]-<language>-<theme>-{checks,uia}.txt` and the screenshots
# `446-tray-<mode>[-<device>][-one-earbud|-fault]-<language>-<theme>-<name>.png`. The log never contains the config directory, the
# worktree path, the output directory, the temp directory, the user profile or the host name.

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'windows-uia-guard.ps1')
$uiaGuard = Enter-WindowsUiaGuard
try {
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
$OutputEncoding = [System.Text.UTF8Encoding]::new($false)

$repoRoot = Split-Path -Parent $PSScriptRoot
if (-not $ExePath) { $ExePath = Join-Path $repoRoot 'target/debug/openscl4.exe' }
$ExePath = (Resolve-Path -LiteralPath $ExePath).Path
$panelTitle = [IO.Path]::GetFileNameWithoutExtension($ExePath)
$variantTag = if ($PilotOpener -eq 'virtual-one-earbud') { '-one-earbud' } elseif ($Scenario -eq 'fault') { '-fault' } else { '' }
if (-not $OutDir) {
    $deviceTag = if ($Device -eq 'A3954') { '' } else { "-$($Device.ToLowerInvariant())" }
    $OutDir = Join-Path $repoRoot ".local/tray-446/$Mode$deviceTag$variantTag-$Language-$Theme"
}
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$OutDir = (Resolve-Path -LiteralPath $OutDir).Path
if (-not $EndWith) { $EndWith = if ($Mode -eq 'release') { 'panel' } else { 'menu' } }
if ($PilotOpener -eq 'virtual-one-earbud' -and ($Mode -ne 'pilot' -or $Device -ne 'A3949')) {
    throw '-PilotOpener virtual-one-earbud is the debug pilot one-earbud A3949 responder; use -Mode pilot -Device A3949'
}
if ($Scenario -eq 'fault' -and ($Mode -ne 'pilot' -or $Device -ne 'A3954' -or $PilotOpener -ne 'virtual-fault')) {
    throw '-Scenario fault requires -Mode pilot -Device A3954 -PilotOpener virtual-fault'
}
if ($PilotOpener -eq 'virtual-fault' -and $Scenario -ne 'fault') {
    throw '-PilotOpener virtual-fault is driven by -Scenario fault'
}
if ($Scenario -eq 'fault' -and $Language -ne 'en') {
    throw 'the fault/recovery scenario currently records its UI assertions in English; use -Language en'
}

$suffix = if ($Device -eq 'A3954') { '' } else { "-$($Device.ToLowerInvariant())" }
$stem = "$EvidenceSet-tray-$Mode$suffix$variantTag-$Language-$Theme"

. (Join-Path $PSScriptRoot 'tray-check-helpers.ps1')
Add-Type -AssemblyName System.Drawing, UIAutomationClient, UIAutomationTypes
Add-Type @'
using System;
using System.Text;
using System.Collections.Generic;
using System.Runtime.InteropServices;

public class TrayRectInfo {
    public int Left; public int Top; public int Right; public int Bottom;
    public int Width { get { return Right - Left; } }
    public int Height { get { return Bottom - Top; } }
}

public class TrayWindowInfo {
    public long Hwnd; public uint ProcessId; public string ClassName; public string Title;
    public bool Visible; public int Left, Top, Right, Bottom, Width, Height; public long ExStyle;
}

public class TrayMenuEntry {
    public string Title; public bool Enabled; public bool IsSubmenu; public bool Separator;
    public int Depth; public int Index; public uint Id;
    public int Left, Top, Right, Bottom; public bool HasRect;
}

public class TrayNative {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
    [StructLayout(LayoutKind.Sequential)] public struct MONITORINFO { public int cbSize; public RECT rcMonitor; public RECT rcWork; public uint dwFlags; }
    public delegate bool EnumWindowsProc(IntPtr hwnd, IntPtr lParam);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc callback, IntPtr lParam);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint processId);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetClassNameW(IntPtr hwnd, StringBuilder text, int count);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowTextW(IntPtr hwnd, StringBuilder text, int count);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
    [DllImport("user32.dll", EntryPoint = "GetWindowLongPtrW")] public static extern IntPtr GetWindowLongPtrW(IntPtr hwnd, int index);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern bool GetCursorPos(out POINT point);
    [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT point);
    [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr hwnd, uint flags);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint dx, uint dy, uint data, UIntPtr extra);
    [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr hwnd, uint message, IntPtr wParam, IntPtr lParam);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr SendMessageW(IntPtr hwnd, uint message, IntPtr wParam, IntPtr lParam);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string className, string windowName);
    [DllImport("user32.dll")] public static extern IntPtr GetSubMenu(IntPtr menu, int position);
    [DllImport("user32.dll")] public static extern int GetMenuItemCount(IntPtr menu);
    [DllImport("user32.dll")] public static extern uint GetMenuItemID(IntPtr menu, int position);
    [DllImport("user32.dll")] public static extern uint GetMenuState(IntPtr menu, uint id, uint flags);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetMenuStringW(IntPtr menu, uint item, StringBuilder text, int maxCount, uint flags);
    [DllImport("user32.dll")] public static extern bool GetMenuItemRect(IntPtr hwnd, IntPtr menu, uint item, out RECT rect);
    [DllImport("user32.dll")] public static extern IntPtr MonitorFromWindow(IntPtr hwnd, uint flags);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern bool GetMonitorInfoW(IntPtr monitor, ref MONITORINFO info);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr value);
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr hwnd, IntPtr hdc, uint flags);

    public const uint MN_GETHMENU = 0x01E1;

    public static void InitDpi() {
        if (!SetProcessDpiAwarenessContext(new IntPtr(-4))) { SetProcessDPIAware(); }
    }

    public static TrayWindowInfo Info(long hwnd) {
        IntPtr h = new IntPtr(hwnd);
        var info = new TrayWindowInfo();
        info.Hwnd = hwnd;
        uint pid; GetWindowThreadProcessId(h, out pid); info.ProcessId = pid;
        var cls = new StringBuilder(256); GetClassNameW(h, cls, 256); info.ClassName = cls.ToString();
        var title = new StringBuilder(512); GetWindowTextW(h, title, 512); info.Title = title.ToString();
        info.Visible = IsWindowVisible(h);
        RECT r; GetWindowRect(h, out r);
        info.Left = r.Left; info.Top = r.Top; info.Right = r.Right; info.Bottom = r.Bottom;
        info.Width = r.Right - r.Left; info.Height = r.Bottom - r.Top;
        info.ExStyle = GetWindowLongPtrW(h, -20).ToInt64() & 0xFFFFFFFFL;
        return info;
    }

    public static TrayWindowInfo[] Windows() {
        var list = new List<TrayWindowInfo>();
        EnumWindows((h, l) => { list.Add(Info(h.ToInt64())); return true; }, IntPtr.Zero);
        return list.ToArray();
    }

    public static TrayRectInfo Rect(long hwnd) {
        var info = Info(hwnd);
        return new TrayRectInfo { Left = info.Left, Top = info.Top, Right = info.Right, Bottom = info.Bottom };
    }

    public static TrayRectInfo WorkArea(long hwnd) {
        IntPtr h = new IntPtr(hwnd);
        IntPtr monitor = MonitorFromWindow(h, 2);
        var info = new MONITORINFO(); info.cbSize = Marshal.SizeOf(typeof(MONITORINFO));
        if (monitor == IntPtr.Zero || !GetMonitorInfoW(monitor, ref info)) { throw new InvalidOperationException("GetMonitorInfoW failed"); }
        return new TrayRectInfo { Left = info.rcWork.Left, Top = info.rcWork.Top, Right = info.rcWork.Right, Bottom = info.rcWork.Bottom };
    }

    public static uint Dpi(long hwnd) { return GetDpiForWindow(new IntPtr(hwnd)); }
    public static long Foreground() { return GetForegroundWindow().ToInt64(); }
    public static long FindWindowClass(string cls) { return FindWindowW(cls, null).ToInt64(); }

    public static bool MatchesMainWindow(uint expectedPid, uint actualPid, string className, string title) {
        return expectedPid != 0 && actualPid == expectedPid && className == "Window Class" &&
            title.EndsWith(" \u2014 OpenSCL4", StringComparison.Ordinal);
    }

    public static long OverflowWindow() {
        long found = 0;
        EnumWindows((h, l) => {
            if (!IsWindowVisible(h)) return true;
            var cls = new StringBuilder(256); GetClassNameW(h, cls, 256);
            if (cls.ToString().Contains("TopLevelWindowForOverflowXamlIsland")) { found = h.ToInt64(); return false; }
            return true;
        }, IntPtr.Zero);
        return found;
    }

    public static long MenuWindow(uint pid) {
        long found = 0;
        EnumWindows((h, l) => {
            if (!IsWindowVisible(h)) return true;
            uint p; GetWindowThreadProcessId(h, out p);
            if (p != pid) return true;
            var cls = new StringBuilder(64); GetClassNameW(h, cls, 64);
            if (cls.ToString() == "#32768") { found = h.ToInt64(); return false; }
            return true;
        }, IntPtr.Zero);
        return found;
    }

    private static void RequirePointerWindow(long hwnd, int x, int y, int settleMilliseconds) {
        if (hwnd == 0 || !SetCursorPos(x, y)) {
            throw new InvalidOperationException("Could not move the pointer to the selected test window.");
        }
        System.Threading.Thread.Sleep(settleMilliseconds);
        POINT point;
        if (!GetCursorPos(out point) || point.X != x || point.Y != y ||
            GetAncestor(WindowFromPoint(point), 2).ToInt64() != hwnd) {
            throw new InvalidOperationException("Input stopped because the pointer is outside the selected test window.");
        }
    }

    private static void RequireForeground(long hwnd) {
        if (hwnd == 0 || Foreground() != hwnd) {
            throw new InvalidOperationException("Input stopped because the selected test window is not foreground.");
        }
    }

    public static void Click(long hwnd, int x, int y, bool right, long foregroundHwnd) {
        RequirePointerWindow(hwnd, x, y, 140);
        // A taskbar click, or a click outside the tray panel, may activate the destination itself.
        if (foregroundHwnd != 0) RequireForeground(foregroundHwnd);
        uint down = right ? 8u : 2u;
        uint up = right ? 16u : 4u;
        mouse_event(down, 0, 0, 0, UIntPtr.Zero);
        System.Threading.Thread.Sleep(70);
        mouse_event(up, 0, 0, 0, UIntPtr.Zero);
    }

    public static void Move(int x, int y) {
        SetCursorPos(x, y);
    }

    public static void Wheel(long hwnd, int x, int y, int delta) {
        RequirePointerWindow(hwnd, x, y, 120);
        RequireForeground(hwnd);
        mouse_event(0x0800, 0, 0, unchecked((uint)delta), UIntPtr.Zero);
    }

    public static void Key(long foregroundHwnd, byte vk) {
        RequireForeground(foregroundHwnd);
        keybd_event(vk, 0, 0, UIntPtr.Zero);
        keybd_event(vk, 0, 2, UIntPtr.Zero);
        System.Threading.Thread.Sleep(190);
    }

    public static void PostClose(long hwnd) {
        PostMessageW(new IntPtr(hwnd), 0x0010, IntPtr.Zero, IntPtr.Zero);
    }

    public static TrayMenuEntry[] ReadMenu(long menuHwnd) {
        IntPtr hwnd = new IntPtr(menuHwnd);
        IntPtr hmenu = SendMessageW(hwnd, MN_GETHMENU, IntPtr.Zero, IntPtr.Zero);
        var list = new List<TrayMenuEntry>();
        if (hmenu == IntPtr.Zero) return list.ToArray();
        ReadMenuRec(hwnd, hmenu, 0, list);
        return list.ToArray();
    }

    static void ReadMenuRec(IntPtr hwnd, IntPtr menu, int depth, List<TrayMenuEntry> list) {
        int count = GetMenuItemCount(menu);
        for (int i = 0; i < count; i++) {
            var entry = new TrayMenuEntry();
            entry.Depth = depth; entry.Index = i;
            var title = new StringBuilder(1024);
            GetMenuStringW(menu, (uint)i, title, 1024, 0x0400);
            entry.Title = title.ToString();
            entry.Id = GetMenuItemID(menu, i);
            uint state = GetMenuState(menu, (uint)i, 0x0400);
            entry.Enabled = (state & 0x3) == 0;
            IntPtr sub = GetSubMenu(menu, i);
            entry.IsSubmenu = sub != IntPtr.Zero;
            entry.Separator = entry.Id == 0 && entry.Title.Length == 0 && sub == IntPtr.Zero;
            RECT rect;
            if (GetMenuItemRect(hwnd, menu, (uint)i, out rect) && rect.Right > rect.Left && rect.Bottom > rect.Top) {
                entry.HasRect = true;
                entry.Left = rect.Left; entry.Top = rect.Top; entry.Right = rect.Right; entry.Bottom = rect.Bottom;
            }
            list.Add(entry);
            if (sub != IntPtr.Zero) { ReadMenuRec(hwnd, sub, depth + 1, list); }
        }
    }
}
'@
[TrayNative]::InitDpi()

$checks = New-Object System.Collections.Generic.List[string]
$failures = New-Object System.Collections.Generic.List[string]
$log = New-Object System.Collections.Generic.List[string]
$script:createdProcesses = New-Object System.Collections.Generic.List[object]
$script:recoveredFromClippedFirstShow = $false

function Add-Log([string]$line) { $log.Add($line) }
function Check([string]$name, [bool]$condition) {
    if ($condition) { $checks.Add("PASS $name"); Write-Output "PASS $name" }
    else { $checks.Add("FAIL $name"); $failures.Add($name); Write-Output "FAIL $name" }
}
function Step([string]$title) { $log.Add("=== $title ===") }

# Reads the pilot log while the app is still running, so a target switch can be checked at its own moment.
function Get-AppLogLinesNow([string]$configDirectory) {
    $logFile = Join-Path $configDirectory 'logs/openscl4.log'
    if (-not (Test-Path -LiteralPath $logFile)) { return @() }
    return @(Get-Content -LiteralPath $logFile)
}

function Get-PilotLogEventsNow([string]$configDirectory) {
    return @(Get-PilotSessionEvents -Lines @(Get-AppLogLinesNow $configDirectory))
}

function Get-UiaElements([long]$hwnd) {
    if ($hwnd -eq 0) { return @() }
    try {
        $element = [System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]$hwnd)
        return @($element.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition))
    } catch { return @() }
}

function Describe-Element($element) {
    try {
        $current = $element.Current
        $role = $current.ControlType.ProgrammaticName -replace 'ControlType\.', ''
        $name = ([string]$current.Name) -replace "`r?`n", '\n'
        $rect = $current.BoundingRectangle
        $line = "$role name='$name' enabled=$($current.IsEnabled) focusable=$($current.IsKeyboardFocusable) rect=($([int]$rect.Left),$([int]$rect.Top),$([int]$rect.Right),$([int]$rect.Bottom))"
        $help = ''
        try { $help = ([string]$current.HelpText) -replace "`r?`n", '\n' } catch {}
        if ($help) { $line += " description='$help'" }
        $pattern = $null
        if ($element.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$pattern)) {
            $line += " toggle=$($pattern.Current.ToggleState)"
        }
        return $line
    } catch { return '' }
}

function Get-UiaTree([long]$hwnd) {
    $lines = New-Object System.Collections.Generic.List[string]
    foreach ($element in (Get-UiaElements $hwnd)) {
        $description = Describe-Element $element
        if ($description) { $lines.Add($description) }
    }
    return ($lines -join "`n")
}

function Wait-TreeMatch([long]$hwnd, [string]$pattern, [int]$timeoutSeconds = 15) {
    $deadline = (Get-Date).AddSeconds($timeoutSeconds)
    $tree = ''
    do {
        $tree = Get-UiaTree $hwnd
        if ($tree -match $pattern) { return $tree }
        Start-Sleep -Milliseconds 250
    } while ((Get-Date) -lt $deadline)
    return $tree
}

function Wait-Condition([scriptblock]$condition, [int]$timeoutSeconds = 15, [int]$pollMilliseconds = 200) {
    $deadline = (Get-Date).AddSeconds($timeoutSeconds)
    do {
        try { if (& $condition) { return $true } } catch {}
        Start-Sleep -Milliseconds $pollMilliseconds
    } while ((Get-Date) -lt $deadline)
    return $false
}

function Find-UiaElement([long]$hwnd, [scriptblock]$predicate) {
    foreach ($element in (Get-UiaElements $hwnd)) {
        try { if (& $predicate $element) { return $element } } catch {}
    }
    return $null
}

function Get-UiaFocusedElement {
    return [System.Windows.Automation.AutomationElement]::FocusedElement
}

function Get-FocusedInfo([long]$hwnd) {
    if ($null -eq (Get-CaptureTarget $hwnd 'Panel')) { return $null }
    try {
        $focused = Get-UiaFocusedElement
        if ($null -eq $focused) { return $null }
        $current = $focused.Current
        if ($current.ProcessId -ne $script:appPid) { return $null }
        $info = [pscustomobject]@{
            Name = [string]$current.Name
            Role = $current.ControlType.ProgrammaticName -replace 'ControlType\.', ''
            ProcessId = [int]$current.ProcessId
        }
        if ($null -eq (Get-CaptureTarget $hwnd 'Panel')) { return $null }
        return $info
    } catch { return $null }
}

function Test-MainWindow($windowInfo, [uint32]$processId) {
    return [TrayNative]::MatchesMainWindow($processId, $windowInfo.ProcessId, $windowInfo.ClassName, $windowInfo.Title)
}

function Test-PanelWindow($windowInfo, [uint32]$processId) {
    # TrayPanelWindow has Slint's default title, which is the executable's name.
    return ($processId -ne 0 -and $windowInfo.ProcessId -eq $processId -and
        $windowInfo.ClassName -ceq 'Window Class' -and $windowInfo.Title -eq $panelTitle)
}

function Get-MainWindow([uint32]$processId, [bool]$visibleOnly = $false) {
    foreach ($candidate in [TrayNative]::Windows()) {
        if ($visibleOnly -and -not $candidate.Visible) { continue }
        if (Test-MainWindow $candidate $processId) { return $candidate }
    }
    return $null
}

function Get-PanelWindow([uint32]$processId, [bool]$visibleOnly = $false) {
    foreach ($candidate in [TrayNative]::Windows()) {
        if ($visibleOnly -and -not $candidate.Visible) { continue }
        if (Test-PanelWindow $candidate $processId) { return $candidate }
    }
    return $null
}

function Assert-TrayAppWindow([long]$hwnd, [switch]$MainOnly) {
    $info = [TrayNative]::Info($hwnd)
    if (-not $info.Visible -or
        (-not (Test-MainWindow $info $script:appPid) -and ($MainOnly -or -not (Test-PanelWindow $info $script:appPid)))) {
        throw 'Input stopped because the selected window is no longer visible in the launched OpenSCL4 process.'
    }
}

function Close-MainWindow([long]$hwnd) {
    Assert-TrayAppWindow $hwnd -MainOnly
    [TrayNative]::PostClose($hwnd)
}

function Activate-MainWindow([long]$hwnd) {
    Assert-TrayAppWindow $hwnd -MainOnly
    if (-not (Set-WindowsUiaForeground ([IntPtr]$hwnd) $script:appPid)) {
        throw 'The OpenSCL4 main window did not take the foreground.'
    }
}

function Send-PanelKey([long]$hwnd, [byte]$key) {
    $info = [TrayNative]::Info($hwnd)
    if (-not $info.Visible -or -not (Test-PanelWindow $info $script:appPid)) {
        throw 'Input stopped because the selected window is no longer the OpenSCL4 tray panel.'
    }
    [TrayNative]::Key($hwnd, $key)
}

function Get-NativeMenuForeground([long]$hwnd) {
    # Windows tracks the popup for its owner window, which holds the foreground while the menu is open.
    if ($hwnd -eq 0 -or [TrayNative]::MenuWindow($script:appPid) -ne $hwnd) {
        throw 'Input stopped because the selected OpenSCL4 tray menu is no longer open.'
    }
    $foreground = [TrayNative]::Info([TrayNative]::Foreground())
    if ($foreground.ProcessId -ne $script:appPid) {
        throw 'Input stopped because the OpenSCL4 tray menu does not own the foreground.'
    }
    return $foreground.Hwnd
}

function Dismiss-NativeTrayMenu([long]$hwnd) {
    [TrayNative]::Key((Get-NativeMenuForeground $hwnd), 0x1B)
}

function Click-NativeTrayMenuEntry([long]$hwnd, $entry) {
    $foreground = Get-NativeMenuForeground $hwnd
    [TrayNative]::Click($hwnd, [int](($entry.Left + $entry.Right) / 2), [int](($entry.Top + $entry.Bottom) / 2), $false, $foreground)
}

function Get-CaptureTarget([long]$hwnd, [string]$surface) {
    $info = [TrayNative]::Info($hwnd)
    if (-not $info.Visible -or $info.ProcessId -ne $script:appPid -or $info.Width -le 0 -or $info.Height -le 0) {
        return $null
    }
    switch ($surface) {
        'Main' { if (Test-MainWindow $info $script:appPid) { return $info } }
        'Panel' { if ((Test-PanelWindow $info $script:appPid) -and [TrayNative]::Foreground() -eq $hwnd) { return $info } }
        'Menu' {
            # The popup belongs to the foreground tray owner rather than taking foreground itself.
            if ($info.ClassName -eq '#32768' -and [TrayNative]::MenuWindow($script:appPid) -eq $hwnd -and
                [TrayNative]::Info([TrayNative]::Foreground()).ProcessId -eq $script:appPid) { return $info }
        }
    }
    return $null
}

function Save-WindowCapture([string]$name, [long]$hwnd, [ValidateSet('Main','Panel','Menu')][string]$surface = 'Main') {
    $info = Get-CaptureTarget $hwnd $surface
    if ($null -eq $info) { Add-Log "skipped ${name}.png: the OpenSCL4 capture target is unavailable"; return $null }
    $bitmap = New-Object System.Drawing.Bitmap $info.Width, $info.Height
    try {
        $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
        try {
            $hdc = $graphics.GetHdc()
            try { $printed = [TrayNative]::PrintWindow([IntPtr]$hwnd, $hdc, 2) }
            finally { $graphics.ReleaseHdc($hdc) }
        } finally { $graphics.Dispose() }
        $after = Get-CaptureTarget $hwnd $surface
        if (-not $printed -or $null -eq $after -or $after.Width -ne $info.Width -or $after.Height -ne $info.Height) {
            Add-Log "skipped ${name}.png: PrintWindow failed or the OpenSCL4 capture target changed"
            return $null
        }
        $fileName = "$stem-$name.png"
        $bitmap.Save((Join-Path $OutDir $fileName), [System.Drawing.Imaging.ImageFormat]::Png)
        Add-Log "saved $fileName ($($info.Width)x$($info.Height) PrintWindow capture of the app's own window)"
        return $fileName
    } finally { $bitmap.Dispose() }
}

function Click-UiaElement([long]$hwnd, $element) {
    $rect = $element.Current.BoundingRectangle
    if ($rect.IsEmpty -or $rect.Width -le 0 -or $rect.Height -le 0) { return $false }
    Assert-TrayAppWindow $hwnd
    if ($element.Current.ProcessId -ne $script:appPid) { throw 'The selected UI Automation element has a different owner.' }
    [TrayNative]::Click($hwnd, [int](($rect.Left + $rect.Right) / 2), [int](($rect.Top + $rect.Bottom) / 2), $false, $hwnd)
    Start-Sleep -Milliseconds 350
    return $true
}

function Invoke-NamedPattern([long]$hwnd, [string]$name, $patternType) {
    $element = Find-UiaElement $hwnd { param($e) $e.Current.Name -eq $name }
    if ($null -eq $element) { return $false }
    $pattern = $null
    if ($element.TryGetCurrentPattern($patternType, [ref]$pattern)) {
        try { $pattern.Invoke(); Start-Sleep -Milliseconds 500; return $true } catch { return $false }
    }
    return $false
}

function Click-NamedElement([long]$hwnd, [string]$name) {
    $element = Find-UiaElement $hwnd { param($e) $e.Current.Name -eq $name -and -not $e.Current.IsOffscreen }
    if ($null -eq $element) { return $false }
    return (Click-UiaElement $hwnd $element)
}

function Get-PanelButton($panelHwnd, [string]$name) {
    return Find-UiaElement $panelHwnd { param($e) $e.Current.ControlType -eq [System.Windows.Automation.ControlType]::Button -and $e.Current.Name -eq $name }
}

function Get-PanelToggleState([long]$panelHwnd, [string]$name) {
    $element = Get-PanelButton $panelHwnd $name
    if ($null -eq $element) { return '' }
    $pattern = $null
    if ($element.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$pattern)) {
        return [string]$pattern.Current.ToggleState
    }
    return ''
}

function Get-PanelFocusableButtons([long]$panelHwnd) {
    $names = New-Object System.Collections.Generic.List[string]
    foreach ($element in (Get-UiaElements $panelHwnd)) {
        try {
            if ($element.Current.ControlType -eq [System.Windows.Automation.ControlType]::Button -and $element.Current.IsKeyboardFocusable -and $element.Current.IsEnabled) {
                $names.Add([string]$element.Current.Name)
            }
        } catch {}
    }
    return ,$names.ToArray()
}

function Get-TrayIcon {
    $taskbarHwnd = [TrayNative]::FindWindowClass('Shell_TrayWnd')
    if ($taskbarHwnd -eq 0) { throw 'the Windows taskbar window was not found' }
    $taskbar = [TrayNative]::Rect($taskbarHwnd)
    # A promoted icon sits directly in Shell_TrayWnd's own UIA tree.
    $shell = [System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]$taskbarHwnd)
    try {
        $descendants = $shell.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
        foreach ($element in $descendants) {
            try {
                if ($element.Current.AutomationId -ne 'NotifyItemIcon') { continue }
                if ($element.Current.Name -notlike 'OpenSCL4*') { continue }
                $rect = $element.Current.BoundingRectangle
                if ($rect.Width -le 0 -or $rect.Height -le 0) { continue }
                if ($rect.Top -ge ($taskbar.Top - 2) -and $rect.Bottom -le ($taskbar.Bottom + 2)) {
                    return [pscustomobject]@{ Left = [int]$rect.Left; Top = [int]$rect.Top; Right = [int]$rect.Right; Bottom = [int]$rect.Bottom; Place = 'taskbar'; TrayRect = $taskbar; Hwnd = $taskbarHwnd }
                }
            } catch {}
        }
    } catch {}
    # Otherwise open the overflow flyout with a real click on its chevron and take the icon inside the flyout.
    $overflowHwnd = [TrayNative]::OverflowWindow()
    if ($overflowHwnd -eq 0) {
        $chevron = $null
        try {
            $shellElements = $shell.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
            foreach ($element in $shellElements) {
                try {
                    if ($element.Current.AutomationId -eq 'SystemTrayIcon' -and $element.Current.ControlType -eq [System.Windows.Automation.ControlType]::Button -and $element.Current.Name -match 'скрытые значки|hidden icons') { $chevron = $element; break }
                } catch {}
            }
        } catch {}
        if ($null -eq $chevron) { Stop-TrayIconCheck 'The notification-area overflow chevron was not found.' }
        $chevronRect = $chevron.Current.BoundingRectangle
        [TrayNative]::Click($taskbarHwnd, [int](($chevronRect.Left + $chevronRect.Right) / 2), [int](($chevronRect.Top + $chevronRect.Bottom) / 2), $false, 0)
        $opened = Wait-Condition { [TrayNative]::OverflowWindow() -ne 0 } 4 100
        if (-not $opened) { Stop-TrayIconCheck 'The notification-area overflow flyout did not open.' }
        Start-Sleep -Milliseconds 300
        $overflowHwnd = [TrayNative]::OverflowWindow()
    }
    $overflow = [TrayNative]::Rect($overflowHwnd)
    $root = [System.Windows.Automation.AutomationElement]::RootElement
    $condition = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::AutomationIdProperty, 'NotifyItemIcon')
    $items = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants, $condition)
    foreach ($element in $items) {
        try {
            if ($element.Current.Name -notlike 'OpenSCL4*') { continue }
            $rect = $element.Current.BoundingRectangle
            if ($rect.Width -le 0 -or $rect.Height -le 0) { continue }
            $insideX = $rect.Left -ge ($overflow.Left - 4) -and $rect.Right -le ($overflow.Right + 4)
            $insideY = $rect.Top -ge ($overflow.Top - 4) -and $rect.Bottom -le ($overflow.Bottom + 4)
            if ($insideX -and $insideY) {
                # Explorer exposes the overflow icon before the flyout is ready for input.
                # Let the pointer settle, then recheck the target before the single real click.
                [TrayNative]::Move([int](($rect.Left + $rect.Right) / 2), [int](($rect.Top + $rect.Bottom) / 2))
                Start-Sleep -Milliseconds 600
                if ([TrayNative]::OverflowWindow() -ne $overflowHwnd -or
                    $element.Current.Name -notlike 'OpenSCL4*' -or
                    -not $element.Current.BoundingRectangle.Equals($rect)) { continue }
                return [pscustomobject]@{ Left = [int]$rect.Left; Top = [int]$rect.Top; Right = [int]$rect.Right; Bottom = [int]$rect.Bottom; Place = 'overflow'; TrayRect = $taskbar; Hwnd = $overflowHwnd }
            }
        } catch {}
    }
    Stop-TrayIconCheck 'The OpenSCL4 notification-area icon was not found in the taskbar or overflow flyout.'
}

function Stop-TrayIconCheck([string]$reason) {
    $message = "$reason If Windows rejected registration (Shell_NotifyIconW(NIM_ADD)), check the integrity levels of OpenSCL4 and Explorer. If the build runs at Low integrity, set CARGO_TARGET_DIR to a normal Medium-integrity build directory and rebuild."
    Add-Log $message
    throw $message
}

function Show-PanelByTrayClick {
    $icon = Get-TrayIcon
    $iconX = [int](($icon.Left + $icon.Right) / 2)
    $iconY = [int](($icon.Top + $icon.Bottom) / 2)
    Add-Log "tray icon: place=$($icon.Place) rect=($($icon.Left),$($icon.Top),$($icon.Right),$($icon.Bottom))"
    [TrayNative]::Click($icon.Hwnd, $iconX, $iconY, $false, 0)
    $visible = Wait-Condition { $null -ne (Get-PanelWindow $script:appPid $true) } 4 100
    return $visible
}

function Get-ContentRects([long]$panelHwnd) {
    $rects = New-Object System.Collections.Generic.List[object]
    foreach ($element in (Get-UiaElements $panelHwnd)) {
        try {
            $name = [string]$element.Current.Name
            $role = $element.Current.ControlType.ProgrammaticName -replace 'ControlType\.', ''
            if ($name -eq $labels.Root -or ($role -eq 'Button' -and ($name -eq $labels.Open -or $name -eq $labels.Quit))) {
                $rects.Add($element.Current.BoundingRectangle)
            }
        } catch {}
    }
    return $rects.ToArray()
}

# Visible shell popup windows (the tray icon's Xaml_WindowedPopupClass "PopupHost" tooltip or a classic
# tooltips_class32) that currently intersect the panel's window rectangle.
function Get-ShellPopupsOver([long]$panelHwnd) {
    $panel = [TrayNative]::Info($panelHwnd)
    $found = New-Object System.Collections.Generic.List[object]
    foreach ($candidate in [TrayNative]::Windows()) {
        if (-not $candidate.Visible -or $candidate.Hwnd -eq $panelHwnd) { continue }
        $className = [string]$candidate.ClassName
        if ($className -ne 'Xaml_WindowedPopupClass' -and $className -notlike 'tooltips_class32*') { continue }
        if (Test-TrayRectOverlap -First $panel -Second $candidate) { $found.Add($candidate) }
    }
    return $found.ToArray()
}

function Park-PanelCursor([long]$panelHwnd) {
    $rect = [TrayNative]::Rect($panelHwnd)
    if ($rect.Width -le 16 -or $rect.Height -le 16) { return }
    # Move the pointer off the tray icon and into the panel's top margin. The shell hover timer can still fire about
    # a second after the click and briefly show an Xaml_WindowedPopupClass "PopupHost" tooltip over the panel footer,
    # so wait past that delay and poll until no shell popup overlaps the panel; nudge the pointer and retry if one
    # lingers. The screenshot is taken only after the overlap count is zero.
    [TrayNative]::Move([int]($rect.Left + 8), [int]($rect.Top + 8))
    Start-Sleep -Milliseconds 1300
    for ($attempt = 0; $attempt -lt 4; $attempt++) {
        $deadline = (Get-Date).AddSeconds(1.5)
        do {
            $overlap = @(Get-ShellPopupsOver $panelHwnd)
            if ($overlap.Count -eq 0) {
                Start-Sleep -Milliseconds 120
                $overlap = @(Get-ShellPopupsOver $panelHwnd)
                if ($overlap.Count -eq 0) { return }
            }
            Start-Sleep -Milliseconds 120
        } while ((Get-Date) -lt $deadline)
        [TrayNative]::Move([int]($rect.Left + 20 + 6 * $attempt), [int]($rect.Top + 6))
        Start-Sleep -Milliseconds 350
    }
    $remaining = @(Get-ShellPopupsOver $panelHwnd)
    if ($remaining.Count -gt 0) {
        Add-Log ("WARNING: shell popup still overlaps the panel before capture: " + (($remaining | ForEach-Object { "$($_.ClassName)/$($_.Title)" }) -join ', '))
    }
}

function Read-MainSliderValue([long]$mainHwnd) {
    $slider = Find-UiaElement $mainHwnd { param($e) $e.Current.ControlType -eq [System.Windows.Automation.ControlType]::Slider -and $e.Current.Name -match '^(Sound mode|Режим звука)' }
    if ($null -eq $slider) { return $null }
    $pattern = $null
    if ($slider.TryGetCurrentPattern([System.Windows.Automation.RangeValuePattern]::Pattern, [ref]$pattern)) { return $pattern.Current.Value }
    return $null
}

function Scroll-MainWindow([long]$mainHwnd, [int]$notches = 6) {
    Assert-TrayAppWindow $mainHwnd -MainOnly
    $rect = [TrayNative]::Rect($mainHwnd)
    $x = $rect.Left + [int]($rect.Width * 0.55)
    $y = $rect.Top + [int]($rect.Height * 0.6)
    for ($i = 0; $i -lt $notches; $i++) {
        [TrayNative]::Wheel($mainHwnd, $x, $y, -120)
        Start-Sleep -Milliseconds 280
    }
}

function Invoke-CardAction([long]$mainHwnd, [string]$code, [string]$action) {
    for ($attempt = 0; $attempt -lt 10; $attempt++) {
        $elements = Get-UiaElements $mainHwnd
        $card = ''
        foreach ($element in $elements) {
            try {
                $name = [string]$element.Current.Name
                if ($name -match '^SOUNDCORE · (.+)$') { $card = $Matches[1]; continue }
                if ($card -eq $code -and $element.Current.ControlType -eq [System.Windows.Automation.ControlType]::Button -and $name -eq $action) {
                    $pattern = $null
                    if ($element.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern, [ref]$pattern)) {
                        $pattern.Invoke()
                        Start-Sleep -Milliseconds 600
                        return $true
                    }
                }
            } catch {}
        }
        if ($attempt -lt 9) { Scroll-MainWindow $mainHwnd 1 }
    }
    return $false
}

function Wait-CardAction([long]$mainHwnd, [string]$code, [string]$action, [int]$timeoutSeconds = 25) {
    $deadline = (Get-Date).AddSeconds($timeoutSeconds)
    while ((Get-Date) -lt $deadline) {
        $elements = Get-UiaElements $mainHwnd
        $card = ''
        foreach ($element in $elements) {
            try {
                $name = [string]$element.Current.Name
                if ($name -match '^SOUNDCORE · (.+)$') { $card = $Matches[1]; continue }
                if ($card -eq $code -and $element.Current.ControlType -eq [System.Windows.Automation.ControlType]::Button -and $name -eq $action) { return $true }
            } catch {}
        }
        Start-Sleep -Milliseconds 350
    }
    return $false
}

# Positive LDAC checks on the supported device pages of the main window: the Overview quick toggle and the Sound and
# effects page must both offer an enabled LDAC control with a TogglePattern state and the localized page note.
function Assert-MainLdacControls([long]$mainHwnd, [string]$deviceName) {
    $overviewLdac = Find-UiaElement $mainHwnd { param($e) $e.Current.ControlType -eq [System.Windows.Automation.ControlType]::Button -and $e.Current.Name -eq 'LDAC' }
    $overviewLdacState = ''
    if ($null -ne $overviewLdac) {
        $togglePattern = $null
        if ($overviewLdac.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$togglePattern)) { $overviewLdacState = [string]$togglePattern.Current.ToggleState }
    }
    $overviewLdacEnabled = ($null -ne $overviewLdac) -and $overviewLdac.Current.IsEnabled
    Add-Log "Overview LDAC quick toggle for $($deviceName): present=$($null -ne $overviewLdac) enabled=$overviewLdacEnabled toggle=$overviewLdacState"
    Check "the Overview quick toggle still offers LDAC for the supported $deviceName device" ($overviewLdacEnabled -and $overviewLdacState -ne '')
    $effectsInvoked = Invoke-NamedPattern $mainHwnd $labels.Effects ([System.Windows.Automation.InvokePattern]::Pattern)
    if (-not $effectsInvoked) { $effectsInvoked = Click-NamedElement $mainHwnd $labels.Effects }
    $ldacNotePattern = [regex]::Escape($labels.LdacPageNote)
    $effectsTree = Wait-TreeMatch $mainHwnd $ldacNotePattern 15
    $ldacControl = Find-UiaElement $mainHwnd { param($e) $e.Current.ControlType -eq [System.Windows.Automation.ControlType]::Button -and $e.Current.Name -eq 'LDAC' }
    $ldacState = ''
    if ($null -ne $ldacControl) {
        $togglePattern = $null
        if ($ldacControl.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$togglePattern)) { $ldacState = [string]$togglePattern.Current.ToggleState }
    }
    $ldacEnabled = ($null -ne $ldacControl) -and $ldacControl.Current.IsEnabled
    Add-Log "Sound and effects page LDAC control for $($deviceName): invoked=$effectsInvoked pageNote=$($effectsTree -match $ldacNotePattern) present=$($null -ne $ldacControl) enabled=$ldacEnabled toggle=$ldacState"
    Check "the Sound and effects page on the tested path still offers the enabled LDAC control for the supported $deviceName device" ($effectsInvoked -and ($effectsTree -match $ldacNotePattern) -and $ldacEnabled -and $ldacState -ne '')
    $null = Save-WindowCapture 'ldac-page' $mainHwnd
}

# ---------------------------------------------------------------------------------------------------------------------
# Language strings used by the scenario (from desktop/translations/<language>/.../openscq30-desktop.po and strings.slint)
# ---------------------------------------------------------------------------------------------------------------------
$labels = if ($Language -eq 'ru') {
    [pscustomobject]@{
        Root = 'Быстрое управление'; Connected = 'Подключено'; SoundMode = 'Режим звука'; QuickPresets = 'Быстрые пресеты'
        Open = 'Открыть OpenSCL4'; Quit = 'Выйти'; Battery = 'Заряд'; Left = 'Левый'; Right = 'Правый'; Case = 'Кейс'
        Noise = 'Шумоподавление'; Transparency = 'Прозрачность'; Normal = 'Обычный'; Airplane = 'Режим полёта'
        NoPresets = 'Пресетов пока нет'; Overview = 'Обзор'; MyDevices = 'Мои устройства'; CreatePreset = 'Создать пресет'
        Create = 'Создать'; Name = 'Название'; Apply = 'Применить'; SidebarQuickPresets = 'Быстрые пресеты'
        Done = 'Готово'; AmbientModeField = 'Режим окружающего звука'
        PresetEditorDescription = 'Пресет применяет только отмеченные настройки. Изменения выбора сохраняются сразу.'
        Settings = 'Настройки'; Appearance = 'Внешний вид'; Effects = 'Звук и эффекты'
        LdacPageNote = 'Windows передаёт звук без LDAC'
        Unknown = 'Неизвестно'; OneEarbudBadge = '1 наушник'
        OneEarbudNote = 'Подключён только один наушник. Эквалайзер недоступен, LDAC нельзя переключить, остальные настройки можно менять.'
        BothEarbudsNeeded = 'Доступен, когда подключены оба наушника'
    }
} else {
    [pscustomobject]@{
        Root = 'Quick controls'; Connected = 'Connected'; SoundMode = 'Sound mode'; QuickPresets = 'Quick presets'
        Open = 'Open OpenSCL4'; Quit = 'Quit'; Battery = 'Battery'; Left = 'Left'; Right = 'Right'; Case = 'Case'
        Noise = 'Noise Canceling'; Transparency = 'Transparency'; Normal = 'Normal'; Airplane = 'Airplane Mode'
        NoPresets = 'No presets yet'; Overview = 'Overview'; MyDevices = 'My devices'; CreatePreset = 'Create preset'
        Create = 'Create'; Name = 'Name'; Apply = 'Apply'; SidebarQuickPresets = 'Quick presets'
        Done = 'Done'; AmbientModeField = 'Ambient Sound Mode'
        PresetEditorDescription = 'Only selected settings are applied with this preset. Changes to this selection are saved immediately.'
        Settings = 'Settings'; Appearance = 'Appearance'; Effects = 'Sound and effects'
        LdacPageNote = 'Windows plays sound without LDAC'
        Unknown = 'Unknown'; OneEarbudBadge = '1 earbud'
        OneEarbudNote = 'Only one earbud is connected. The equalizer is unavailable, LDAC cannot be switched, and other settings can still be changed.'
        BothEarbudsNeeded = 'Available when both earbuds are connected'
    }
}

$isOneEarbud = $PilotOpener -eq 'virtual-one-earbud'
$a3949Batteries = if ($isOneEarbud) {
    @("$($labels.Left): 100 %", "$($labels.Right): $($labels.Unknown)")
} else {
    @("$($labels.Left): 100 %", "$($labels.Right): 80 %")
}
$profile = switch ($Device) {
    'A3954' {
        [pscustomobject]@{
            DeviceName = 'Liberty 4 Pro'
            Batteries = @("$($labels.Left): 96 %", "$($labels.Right): 98 %", "$($labels.Case): 100 %")
            Modes = @($labels.Normal, $labels.Noise, $labels.Transparency)
            SelectedMode = $labels.Noise
            AbsentModes = @($labels.Airplane)
            HasModes = $true
            PresetName = 'Tray 446'
            CardCode = ''
        }
    }
    'A3062' {
        [pscustomobject]@{
            DeviceName = 'Space One Pro'
            Batteries = @("$($labels.Battery): 30 %")
            Modes = @($labels.Noise, $labels.Transparency, $labels.Normal)
            SelectedMode = $labels.Normal
            AbsentModes = @($labels.Airplane)
            HasModes = $true
            PresetName = ''
            CardCode = 'A3062'
        }
    }
    'A3949' {
        [pscustomobject]@{
            DeviceName = 'P20i / P25i / R50i'
            Batteries = $a3949Batteries
            Modes = @()
            SelectedMode = ''
            AbsentModes = @($labels.Noise, $labels.Transparency, $labels.Normal, $labels.Airplane)
            HasModes = $false
            PresetName = ''
            CardCode = 'A3949'
        }
    }
}

# The debug fault seam (#445 W7): OPENSCL4_PILOT_TEST_OPENER=virtual-fault plus the fault directory's consumed
# `drop` and `recover` files. It runs real UI Automation and real tray/panel/window input against the built exe;
# no test callback is used for any UI assertion.
function Invoke-TrayFaultAcceptance {
    Add-Log 'scenario: mode=pilot device=A3954 scenario=fault opener=virtual-fault language=en theme=light contentScale=100'
    Add-Log "exe: $(Split-Path -Leaf $ExePath)"
    Add-Log 'launch: openscl4.exe --desktop-pilot (modular window, fault responder through OPENSCL4_PILOT_TEST_OPENER=virtual-fault)'
    $process = Start-Process -FilePath $ExePath -ArgumentList $pilotArgs -PassThru -NoNewWindow
    $script:createdProcesses.Add($process)
    $script:appPid = [uint32]$process.Id
    $mainReady = Wait-Condition { $null -ne (Get-MainWindow $script:appPid $true) } 35 250
    if (-not $mainReady) { throw 'the fault application did not open its main window' }
    $mainWindow = Get-MainWindow $script:appPid $true
    $mainHwnd = [long]$mainWindow.Hwnd
    Activate-MainWindow $mainHwnd
    Add-Log "main window: hwnd=0x$('{0:X}' -f $mainHwnd) $($mainWindow.Width)x$($mainWindow.Height) at $($mainWindow.Left),$($mainWindow.Top)"
    $readyPattern = "Text name='" + [regex]::Escape($labels.Connected) + "'"
    $readyTree = Wait-TreeMatch $mainHwnd $readyPattern 30
    Check 'the fault-opener pilot connects its initial A3954 session without Bluetooth' ($readyTree -match $readyPattern)
    $startupDeadline = (Get-Date).AddSeconds(8)
    do {
        $startupEvents = @(Get-PilotLogEventsNow $configDirectory)
        if (($startupEvents -join ',') -eq 'opened') { break }
        Start-Sleep -Milliseconds 150
    } while ((Get-Date) -lt $startupDeadline)
    Add-Log ('pilot session events after startup: ' + ($startupEvents -join ','))
    Check 'the fault scenario starts with exactly one opened pilot session' (($startupEvents -join ',') -eq 'opened')

    $overviewInvoked = Invoke-NamedPattern $mainHwnd $labels.Overview ([System.Windows.Automation.InvokePattern]::Pattern)
    if (-not $overviewInvoked) { $overviewInvoked = Click-NamedElement $mainHwnd $labels.Overview }
    $overviewTree = Wait-TreeMatch $mainHwnd ("Slider name='" + [regex]::Escape($labels.SoundMode) + "'") 20
    $initialSlider = Read-MainSliderValue $mainHwnd
    Add-Log "fault baseline Overview slider before drop: $initialSlider"
    Check 'the fault scenario reads the confirmed initial Overview state before the drop' ($overviewInvoked -and ($null -ne $initialSlider) -and ([Math]::Abs($initialSlider - 11) -lt 0.01))
    $null = Save-WindowCapture 'fault-ready-main' $mainHwnd

    Step 'open the tray panel on the connected A3954 before the fault'
    $openedReady = Show-PanelByTrayClick
    Start-Sleep -Milliseconds 800
    $readyPanel = Get-PanelWindow $script:appPid $true
    Check 'the real tray click opens the panel over the connected A3954 before the fault' ($openedReady -and ($null -ne $readyPanel))
    if ($null -eq $readyPanel) { throw 'the tray panel did not open for the fault scenario' }
    $panelHwnd = [long]$readyPanel.Hwnd
    Park-PanelCursor $panelHwnd
    $readyPanelTree = Wait-TreeMatch $panelHwnd ("Text name='" + [regex]::Escape($labels.Connected) + "'") 10
    Add-Log 'ready panel tree:'
    foreach ($line in ($readyPanelTree -split "`n")) { Add-Log "  $line" }
    $readyModesEnabled = $true
    foreach ($modeName in @($labels.Normal, $labels.Noise, $labels.Transparency)) {
        if ($readyPanelTree -notmatch ("(?m)^Button name='" + [regex]::Escape($modeName) + "' enabled=True")) { $readyModesEnabled = $false }
    }
    Check 'the ready panel shows Connected and all three mode actions enabled' ($readyModesEnabled -and ($readyPanelTree -match "(?m)^Button name='" + [regex]::Escape($labels.Noise) + "' enabled=True[^\r\n]*toggle=On"))
    Check 'the ready panel has no Reconnecting status before the drop' (-not ($readyPanelTree -match 'Reconnecting'))
    $null = Save-WindowCapture 'fault-ready-panel' $panelHwnd Panel

    Step 'drop the link through the fault directory while the panel is open'
    Set-Content -LiteralPath (Join-Path $faultDirectory 'drop') -Value 'drop' -NoNewline
    $dropSeen = Wait-Condition { ((Get-AppLogLinesNow $configDirectory) -join "`n") -match 'pilot fault scenario requested a link drop disconnected=true' } 10 100
    Check 'the fault seam reports the requested link drop with disconnected=true' $dropSeen
    $recoveringPanelTree = Wait-TreeMatch $panelHwnd "Text name='Reconnecting" 12
    $recoveringPanel = Get-PanelWindow $script:appPid $true
    Add-Log 'reconnecting panel tree:'
    foreach ($line in ($recoveringPanelTree -split "`n")) { Add-Log "  $line" }
    Check 'the open tray panel switches to Reconnecting after the drop' (($null -ne $recoveringPanel) -and ($recoveringPanelTree -match "(?m)^Text name='Reconnecting") -and ($recoveringPanelTree -match "(?m)^Text name='Liberty 4 Pro'"))
    $modeStatesDisabled = $true
    $modeStatesVisible = $true
    foreach ($modeName in @($labels.Normal, $labels.Noise, $labels.Transparency)) {
        if ($recoveringPanelTree -notmatch ("(?m)^Button name='" + [regex]::Escape($modeName) + "'")) { $modeStatesVisible = $false }
        if ($recoveringPanelTree -notmatch ("(?m)^Button name='" + [regex]::Escape($modeName) + "' enabled=False")) { $modeStatesDisabled = $false }
    }
    Check 'the reconnecting panel keeps the three mode tiles visible but disables every one' ($modeStatesVisible -and $modeStatesDisabled)
    Check 'the reconnecting panel keeps Noise Canceling as the last confirmed selection and leaves Open and Quit enabled' (
        ($recoveringPanelTree -match ("(?m)^Button name='" + [regex]::Escape($labels.Noise) + "' enabled=False[^\r\n]*toggle=On")) -and
        ($recoveringPanelTree -match ("(?m)^Button name='" + [regex]::Escape($labels.Open) + "' enabled=True")) -and
        ($recoveringPanelTree -match ("(?m)^Button name='" + [regex]::Escape($labels.Quit) + "' enabled=True")))
    $recoveringMainTree = Wait-TreeMatch $mainHwnd "Reconnecting to Liberty 4 Pro" 10
    Check 'the main window reports Not connected and Reconnecting to Liberty 4 Pro after the drop' (
        ($recoveringMainTree -match "(?m)^Text name='Not connected'") -and
        ($recoveringMainTree -match "(?m)^Text name='Reconnecting to Liberty 4 Pro'"))
    $null = Save-WindowCapture 'fault-reconnecting-panel' $panelHwnd Panel
    $null = Save-WindowCapture 'fault-reconnecting-main' $mainHwnd

    Step 'a real click on the disabled Normal tile during recovery changes nothing and clears any pending write'
    $normalDisabled = Get-PanelButton $panelHwnd $labels.Normal
    $normalClickDispatched = $false
    if ($null -ne $normalDisabled) {
        $normalClickDispatched = Click-UiaElement $panelHwnd $normalDisabled
    }
    Start-Sleep -Milliseconds 900
    $afterAttemptTree = Get-UiaTree $panelHwnd
    $afterAttemptEvents = @(Get-PilotLogEventsNow $configDirectory)
    Add-Log "after disabled Normal click: events=$($afterAttemptEvents -join ',') reconnecting=$($afterAttemptTree -match 'Reconnecting')"
    Add-Log 'panel tree after disabled Normal click:'
    foreach ($line in ($afterAttemptTree -split "`n")) { Add-Log "  $line" }
    Check 'the disabled Normal click was delivered to the panel without leaving the Reconnecting state' (
        $normalClickDispatched -and ($afterAttemptTree -match "(?m)^Text name='Reconnecting") -and (($afterAttemptEvents -join ',') -eq 'opened'))
    Check 'during recovery the confirmed Noise Canceling selection is unchanged, all modes stay disabled and no pending confirmation is shown' (
        ($afterAttemptTree -match ("(?m)^Button name='" + [regex]::Escape($labels.Noise) + "' enabled=False[^\r\n]*toggle=On")) -and
        ($afterAttemptTree -match ("(?m)^Button name='" + [regex]::Escape($labels.Normal) + "' enabled=False[^\r\n]*toggle=(?!On)")) -and
        -not ($afterAttemptTree -match '(?i)pending|waiting for confirmation|applying|queued'))
    $null = Save-WindowCapture 'fault-recovery-held-panel' $panelHwnd Panel
    Start-Sleep -Milliseconds 700
    Check 'with no recover file the session stays Reconnecting and opens no new session' (
        ((Get-UiaTree $panelHwnd) -match "(?m)^Text name='Reconnecting") -and ((@(Get-PilotLogEventsNow $configDirectory) -join ',') -eq 'opened'))

    Step 'allow recovery and confirm the same session returns to Ready without replaying the refused command'
    Set-Content -LiteralPath (Join-Path $faultDirectory 'recover') -Value 'recover' -NoNewline
    $recoverSeen = Wait-Condition { ((Get-AppLogLinesNow $configDirectory) -join "`n") -match 'pilot fault scenario allows reconnect' } 10 100
    Check 'the fault seam reports recovery allowed' $recoverSeen
    $recoveredReady = Wait-Condition {
        $t = Get-UiaTree $panelHwnd
        ($t -match "(?m)^Text name='Connected'") -and
        ($t -match ("(?m)^Button name='" + [regex]::Escape($labels.Normal) + "' enabled=True")) -and
        ($t -match ("(?m)^Button name='" + [regex]::Escape($labels.Noise) + "' enabled=True"))
    } 25 200
    $recoveredPanelTree = Get-UiaTree $panelHwnd
    Add-Log 'recovered panel tree:'
    foreach ($line in ($recoveredPanelTree -split "`n")) { Add-Log "  $line" }
    $recoveredEvents = @(Get-PilotLogEventsNow $configDirectory)
    Add-Log "after recover: events=$($recoveredEvents -join ',') connected=$($recoveredPanelTree -match 'Connected')"
    Check 'the same tray panel confirms Connected again and re-enables the mode actions after recovery' ($recoveredReady -and ($recoveredPanelTree -match "(?m)^Text name='Connected'"))
    Check 'the recovered panel keeps Noise Canceling selected and Normal unselected: the refused command was not replayed' (
        ($recoveredPanelTree -match ("(?m)^Button name='" + [regex]::Escape($labels.Noise) + "' enabled=True[^\r\n]*toggle=On")) -and
        ($recoveredPanelTree -match ("(?m)^Button name='" + [regex]::Escape($labels.Normal) + "' enabled=True[^\r\n]*toggle=(?!On)")))
    Check 'recovery stays inside the one opened pilot session (no second opened or closed event)' (($recoveredEvents -join ',') -eq 'opened')
    $recoveredMainTree = Wait-TreeMatch $mainHwnd ("Text name='" + [regex]::Escape($labels.Connected) + "'") 15
    $recoveredMain = (Get-UiaTree $mainHwnd)
    Check 'the main window returns to Connected after recovery and no longer reports Reconnecting' (
        ($recoveredMain -match "(?m)^Text name='Connected'") -and
        -not ($recoveredMain -match 'Reconnecting to Liberty 4 Pro'))
    if ($null -eq (Read-MainSliderValue $mainHwnd)) {
        $overviewAgain = Invoke-NamedPattern $mainHwnd $labels.Overview ([System.Windows.Automation.InvokePattern]::Pattern)
        if (-not $overviewAgain) { $overviewAgain = Click-NamedElement $mainHwnd $labels.Overview }
        $null = Wait-TreeMatch $mainHwnd ("Slider name='" + [regex]::Escape($labels.SoundMode) + "'") 15
    }
    $recoveredSlider = Read-MainSliderValue $mainHwnd
    Add-Log "slider before drop=$initialSlider after recovery=$recoveredSlider"
    Check 'the recovered main window still shows the pre-fault confirmed mode (slider 11), so the refused Normal command was not replayed' (
        ($null -ne $recoveredSlider) -and ($null -ne $initialSlider) -and ([Math]::Abs($recoveredSlider - $initialSlider) -lt 0.01))
    $null = Save-WindowCapture 'fault-recovered-panel' $panelHwnd Panel
    $null = Save-WindowCapture 'fault-recovered-main' $mainHwnd

    Step 'a new real click after recovery is accepted by the same session'
    $normalEnabled = Get-PanelButton $panelHwnd $labels.Normal
    $normalClick2 = if ($null -ne $normalEnabled) { Click-UiaElement $panelHwnd $normalEnabled } else { $false }
    $normalNowOn = Wait-Condition { $t = Get-UiaTree $panelHwnd; $t -match ("(?m)^Button name='" + [regex]::Escape($labels.Normal) + "' enabled=True[^\r\n]*toggle=On") } 12 200
    $recoveredAfterClick = Get-UiaTree $panelHwnd
    Check 'a new real click on Normal after recovery is confirmed in the same session' ($normalClick2 -and $normalNowOn -and ($recoveredAfterClick -match ("(?m)^Button name='" + [regex]::Escape($labels.Noise) + "' enabled=True[^\r\n]*toggle=(?!On)")))
    $afterActionSlider = Read-MainSliderValue $mainHwnd
    Check 'the main window reflects the post-recovery Normal click (slider 6)' (($null -ne $afterActionSlider) -and ([Math]::Abs($afterActionSlider - 6) -lt 0.01))
    $null = Save-WindowCapture 'fault-recovered-normal-panel' $panelHwnd Panel

    Step 'explicit Quit via panel after recovery'
    $aliveBeforeQuit = -not $process.HasExited
    $quitButton = Get-PanelButton $panelHwnd $labels.Quit
    $quitStarted = if ($null -ne $quitButton) { Click-UiaElement $panelHwnd $quitButton } else { $false }
    $exited = $process.WaitForExit(12000)
    $quitExitCode = if ($exited) { $process.ExitCode } else { -1 }
    Check 'the explicit Quit via panel after recovery was applied to a running process' $aliveBeforeQuit
    Check 'the explicit Quit via panel after recovery ends the app naturally with exit code 0 (no forced termination)' (
        Test-TrayQuitOutcome -AliveBeforeQuit $aliveBeforeQuit -QuitInvoked $quitStarted -Exited $exited -ExitCode $quitExitCode)
    Start-Sleep -Milliseconds 400
    $logFile = Join-Path $configDirectory 'logs/openscl4.log'
    $logLines = if (Test-Path -LiteralPath $logFile) { @(Get-Content -LiteralPath $logFile) } else { @() }
    Step 'application log'
    Add-Log "log file: logs/openscl4.log ($($logLines.Count) lines)"
    foreach ($line in $logLines) { Add-Log "  $line" }
    $events = @(Get-PilotSessionEvents -Lines $logLines)
    $faultDrops = @($logLines | Where-Object { $_ -match 'pilot fault scenario requested a link drop disconnected=true' })
    $faultRecovers = @($logLines | Where-Object { $_ -match 'pilot fault scenario allows reconnect' })
    Add-Log ('session events: ' + ($events -join ','))
    Check 'the pilot fault scenario keeps one session: opened once and closed once after the final Quit' (($events -join ',') -eq 'opened,closed')
    Check 'the fault log records exactly one requested link drop and one allowed reconnect' (($faultDrops.Count -eq 1) -and ($faultRecovers.Count -eq 1))
    Check 'the pilot log carries no MAC-like device address' (-not (($logLines -join "`n") -match '(?i)\b([0-9A-F]{2}[:-]){5}[0-9A-F]{2}\b'))
}

# Drives one Settings tray-item CheckRow to the requested state through UI Automation, waits until the control
# reports that state and the config file has the matching camelCase key saved. Returns whether both held.
function Set-TrayItemCheckBoxState([long]$mainHwnd, [string]$label, [bool]$wantOn, [string]$configKey, [string]$configFile) {
    $wantWord = if ($wantOn) { 'true' } else { 'false' }
    for ($attempt = 0; $attempt -lt 3; $attempt++) {
        $checkBox = Find-UiaElement $mainHwnd { param($e) $e.Current.ControlType -eq [System.Windows.Automation.ControlType]::CheckBox -and $e.Current.Name -eq $label }
        if ($null -eq $checkBox) { return $false }
        $toggle = $null
        if (-not $checkBox.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$toggle)) { return $false }
        $isOn = $toggle.Current.ToggleState -eq [System.Windows.Automation.ToggleState]::On
        if ($isOn -ne $wantOn) {
            $toggle.Toggle()
            Start-Sleep -Milliseconds 350
        }
        $stateOk = Wait-Condition {
            $c = Find-UiaElement $mainHwnd { param($e) $e.Current.ControlType -eq [System.Windows.Automation.ControlType]::CheckBox -and $e.Current.Name -eq $label }
            $t = $null
            if ($null -ne $c -and $c.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$t)) {
                ($t.Current.ToggleState -eq [System.Windows.Automation.ToggleState]::On) -eq $wantOn
            } else { $false }
        } 5 150
        $saved = Wait-Condition { (Get-Content -LiteralPath $configFile -Raw) -match ("(?m)^" + $configKey + " = " + $wantWord + "\s*$") } 8 150
        if ($stateOk -and $saved) { return $true }
        Start-Sleep -Milliseconds 400
    }
    return $false
}

# Opens the tray panel with the real icon click and activates its Open button to bring the hidden main window back.
function Show-MainWindowFromPanel {
    $opened = Show-PanelByTrayClick
    if (-not $opened) { return $false }
    Start-Sleep -Milliseconds 700
    $panel = Get-PanelWindow $script:appPid $true
    if ($null -eq $panel) { return $false }
    $openButton = Get-PanelButton ([long]$panel.Hwnd) $labels.Open
    if ($null -eq $openButton) { return $false }
    if (-not (Click-UiaElement $panel.Hwnd $openButton)) { return $false }
    return (Wait-Condition { $null -ne (Get-MainWindow $script:appPid $true) } 8 100)
}

# Opens the native tray menu with a real right click and returns its #32768 window handle, or 0.
function Get-OpenNativeTrayMenu([int]$attempts = 3) {
    $menuHwnd = [long]0
    for ($attempt = 0; $attempt -lt $attempts -and $menuHwnd -eq 0; $attempt++) {
        $icon = Get-TrayIcon
        [TrayNative]::Click($icon.Hwnd, [int](($icon.Left + $icon.Right) / 2), [int](($icon.Top + $icon.Bottom) / 2), $true, 0)
        Start-Sleep -Milliseconds 900
        $menuHwnd = [long][TrayNative]::MenuWindow($script:appPid)
    }
    return $menuHwnd
}

# ---------------------------------------------------------------------------------------------------------------------
# Run
# ---------------------------------------------------------------------------------------------------------------------
$configDirectory = Join-Path ([System.IO.Path]::GetTempPath()) ("openscl4-tray-446-" + [guid]::NewGuid().ToString('n'))
New-Item -ItemType Directory -Force -Path $configDirectory | Out-Null
$configFile = Join-Path $configDirectory 'openscl4-config.toml'
Set-Content -Path $configFile -Encoding utf8 -Value @"
language = "$Language"
theme = "$Theme"
contentScale = "$ContentScale"
tray = true
closeToTray = true
"@
$env:OPENSCL4_CONFIG_DIR = $configDirectory
$env:SLINT_BACKEND = 'winit-software'
$pilotArgs = @()
$faultDirectory = ''
$script:faultOwnedDir = ''
Remove-Item Env:RUST_LOG -ErrorAction SilentlyContinue
Remove-Item Env:OPENSCQ30_DEMO -ErrorAction SilentlyContinue
$env:OPENSCL4_PILOT_TEST_OPENER = $PilotOpener
$pilotArgs = @('--desktop-pilot')
if ($PilotOpener -eq 'virtual-fault') {
    if ($FaultDir) {
        $faultDirectory = $FaultDir
    } else {
        $faultDirectory = Join-Path ([System.IO.Path]::GetTempPath()) ('openscl4-tray-446-fault-' + [guid]::NewGuid().ToString('n'))
        $script:faultOwnedDir = $faultDirectory
    }
    New-Item -ItemType Directory -Force -Path $faultDirectory | Out-Null
    Remove-Item -LiteralPath (Join-Path $faultDirectory 'drop') -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath (Join-Path $faultDirectory 'recover') -ErrorAction SilentlyContinue
    $faultDirectory = (Resolve-Path -LiteralPath $faultDirectory).Path
    $env:OPENSCL4_PILOT_TEST_FAULT_DIR = $faultDirectory
} else {
    Remove-Item Env:OPENSCL4_PILOT_TEST_FAULT_DIR -ErrorAction SilentlyContinue
}
$process = $null
$script:appPid = [uint32]0
$mainHwnd = [long]0
$panelHwnd = [long]0
$script:presetCreated = $false
$script:initialSlider = $null

if ($Scenario -eq 'fault') {
    try {
        Invoke-TrayFaultAcceptance
    } catch {
        Add-Log "SCENARIO ERROR: $($_.Exception.Message)"
        Write-Output "SCENARIO ERROR: $($_.Exception.Message)"
        Check 'the tray fault acceptance scenario ran to completion' $false
    } finally {
        foreach ($own in $script:createdProcesses) {
            if ($null -ne $own -and -not $own.HasExited) {
                try {
                    $own.Kill()
                    $own.WaitForExit(5000) | Out-Null
                    Add-Log "FORCED TERMINATION of harness-owned pid $($own.Id) during cleanup (not an explicit Quit)"
                } catch {}
            }
        }
        try {
            $scrubbed = Protect-TrayText -Text ($log -join "`r`n") -ConfigDirectory $configDirectory -Worktree $repoRoot -OutDir $OutDir -Temp ([System.IO.Path]::GetTempPath()) -UserProfile $env:USERPROFILE -HostName $env:COMPUTERNAME
            Set-Content -Path (Join-Path $OutDir "$stem-uia.txt") -Value $scrubbed -Encoding utf8
            Set-Content -Path (Join-Path $OutDir "$stem-checks.txt") -Value (($checks -join "`r`n")) -Encoding utf8
        } catch { Write-Output "could not write evidence: $($_.Exception.Message)" }
        Remove-Item -Recurse -Force -Path $configDirectory -ErrorAction SilentlyContinue
        if ($script:faultOwnedDir -and (Test-Path -LiteralPath $script:faultOwnedDir)) {
            Remove-Item -Recurse -Force -LiteralPath $script:faultOwnedDir -ErrorAction SilentlyContinue
        }
    }
    $passed = $checks.Count - $failures.Count
    Write-Output "SUMMARY: PASS=$passed FAIL=$($failures.Count) CHECKS=$($checks.Count)"
    if ($failures.Count -gt 0) {
        Write-Output ('FAILED: ' + ($failures -join '; '))
        exit 1
    }
    Write-Output "PASSED: $($checks.Count) checks; evidence in $OutDir"
    exit 0
}

try {
    Add-Log "scenario: mode=$Mode device=$Device language=$Language theme=$Theme contentScale=$ContentScale endWith=$EndWith"
    Add-Log "exe: $(Split-Path -Leaf $ExePath)"
    if ($Mode -eq 'release') {
        Add-Log "launch: openscl4.exe (default window, responder through OPENSCL4_PILOT_TEST_OPENER=$PilotOpener)"
        $process = Start-Process -FilePath $ExePath -PassThru -NoNewWindow
    } else {
        Add-Log "launch: openscl4.exe --desktop-pilot (modular window, responder through OPENSCL4_PILOT_TEST_OPENER=$PilotOpener)"
        $process = Start-Process -FilePath $ExePath -ArgumentList $pilotArgs -PassThru -NoNewWindow
    }
    $script:createdProcesses.Add($process)
    $script:appPid = [uint32]$process.Id
    $mainReady = Wait-Condition { $null -ne (Get-MainWindow $script:appPid $true) } 35 250
    if (-not $mainReady) { throw 'the application did not open its main window' }
    $mainWindow = Get-MainWindow $script:appPid $true
    $mainHwnd = [long]$mainWindow.Hwnd
    Activate-MainWindow $mainHwnd
    Add-Log "main window: hwnd=0x$('{0:X}' -f $mainHwnd) $($mainWindow.Width)x$($mainWindow.Height) at $($mainWindow.Left),$($mainWindow.Top)"
    $readyPattern = "Text name='" + [regex]::Escape($labels.Connected) + "'|Slider name='" + [regex]::Escape($labels.SoundMode) + "'"
    $connectedTree = Wait-TreeMatch $mainHwnd $readyPattern 30
    Check 'the app connects its debug demo or virtual device without Bluetooth' ($connectedTree -match $readyPattern)
    Add-Log "main window tree after start:"
    foreach ($line in ($connectedTree -split "`n")) { Add-Log "  $line" }
    $startupDeadline = (Get-Date).AddSeconds(8)
    do {
        $startupEvents = @(Get-PilotLogEventsNow $configDirectory)
        if ($startupEvents.Count -ge 1) { break }
        Start-Sleep -Milliseconds 150
    } while ((Get-Date) -lt $startupDeadline)
    Add-Log ('pilot session events after startup: ' + ($startupEvents -join ','))
    Check 'the pilot log records the initial A3954 session opened before any target switch' (($startupEvents -join ',') -eq 'opened')

    if ($Device -ne 'A3954') {
        $showConnected = if ($Language -eq 'ru') { 'Подключено' } else { 'Connected' }
        $connectLabel = if ($Language -eq 'ru') { 'Подключить' } else { 'Connect' }
        $openLabel = if ($Language -eq 'ru') { 'Открыть' } else { 'Open' }
        $connectInvoked = Invoke-CardAction $mainHwnd $profile.CardCode $connectLabel
        Check "the saved $Device virtual record can be connected through its card" $connectInvoked
        $cardOpened = Wait-CardAction $mainHwnd $profile.CardCode $openLabel 25
        Check "the saved $Device record is confirmed by its own model" $cardOpened
        $switchDeadline = (Get-Date).AddSeconds(10)
        do {
            $afterSwitchEvents = @(Get-PilotLogEventsNow $configDirectory)
            if ($afterSwitchEvents.Count -ge 3) { break }
            Start-Sleep -Milliseconds 150
        } while ((Get-Date) -lt $switchDeadline)
        Add-Log ('pilot session events after target switch: ' + ($afterSwitchEvents -join ','))
        Check "the target switch closed the initial A3954 session before opening the saved $Device session" (($afterSwitchEvents -join ',') -eq 'opened,closed,opened')
        if ($isOneEarbud) {
            $overviewInvoked = Invoke-NamedPattern $mainHwnd $labels.Overview ([System.Windows.Automation.InvokePattern]::Pattern)
            if (-not $overviewInvoked) { $overviewInvoked = Click-NamedElement $mainHwnd $labels.Overview }
            $oneEarbudTree = Wait-TreeMatch $mainHwnd ("Text name='" + [regex]::Escape($labels.OneEarbudBadge) + "'") 20
            Add-Log 'main window Overview tree for the one-earbud A3949 target:'
            foreach ($line in ($oneEarbudTree -split "`n")) { if ($line -match '(?i)earbud|Left|Right|Unknown|—|Available when both|Only one earbud|LDAC|Sound mode|Noise|Transparency|Normal|Airplane|Connected') { Add-Log "  $line" } }
            Check 'the main window confirms the A3949 one-earbud state and the missing right battery' (
                $overviewInvoked -and
                ($oneEarbudTree -match ("(?m)^Text name='" + [regex]::Escape($labels.OneEarbudBadge) + "'")) -and
                ($oneEarbudTree -match ("(?m)^Text name='" + [regex]::Escape("$($labels.Left): 100%") + "'")) -and
                ($oneEarbudTree -match ("(?m)^Text name='" + [regex]::Escape("$($labels.Right): —") + "'")))
            Check 'the one-earbud main window explains the unavailable equalizer/LDAC and that both earbuds are needed' (
                ($oneEarbudTree -match [regex]::Escape($labels.OneEarbudNote)) -and
                ($oneEarbudTree -match [regex]::Escape($labels.BothEarbudsNeeded)))
            Check 'the A3949 main window offers no Sound mode/ANC actions and no LDAC control' (
                -not ($oneEarbudTree -match ("(?m)^TabItem name='" + [regex]::Escape($labels.SoundMode) + "'")) -and
                -not ($oneEarbudTree -match "(?m)^Button name='LDAC'") -and
                -not ($oneEarbudTree -match ("(?m)^Button name='" + [regex]::Escape($labels.Noise) + "'")) -and
                -not ($oneEarbudTree -match ("(?m)^Button name='" + [regex]::Escape($labels.Transparency) + "'")) -and
                -not ($oneEarbudTree -match ("(?m)^Button name='" + [regex]::Escape($labels.Normal) + "'")) -and
                -not ($oneEarbudTree -match ("(?m)^Button name='" + [regex]::Escape($labels.Airplane) + "'")))
            $null = Save-WindowCapture 'one-earbud-main' $mainHwnd
        }
        $nothing = Wait-Condition { $null -ne (Get-MainWindow $script:appPid $true) } 5 200
    } else {
        Activate-MainWindow $mainHwnd
        # A quick preset captured from the initial confirmed state (Noise Canceling) so applying it later has a
        # measurable effect on the sound mode and the panel's preset mark.
        $quickPresetsInvoked = Invoke-NamedPattern $mainHwnd $labels.SidebarQuickPresets ([System.Windows.Automation.InvokePattern]::Pattern)
        if (-not $quickPresetsInvoked) { $quickPresetsInvoked = Click-NamedElement $mainHwnd $labels.SidebarQuickPresets }
        $createPresetPattern = '(?m)^' + [regex]::Escape("Button name='$($labels.CreatePreset)'") + ' '
        $presetsPage = Wait-TreeMatch $mainHwnd $createPresetPattern 20
        Check 'the main window opens the Quick presets page' ($quickPresetsInvoked -and ($presetsPage -match $createPresetPattern))
        $createOpened = Invoke-NamedPattern $mainHwnd $labels.CreatePreset ([System.Windows.Automation.InvokePattern]::Pattern)
        if (-not $createOpened) { $createOpened = Click-NamedElement $mainHwnd $labels.CreatePreset }
        $dialogTree = Wait-TreeMatch $mainHwnd ("Edit name='" + [regex]::Escape($labels.Name) + "'") 15
        Check 'the Create preset dialog opens with its name field' ($createOpened -and ($dialogTree -match ("Edit name='" + [regex]::Escape($labels.Name) + "'")))
        $nameEdit = Find-UiaElement $mainHwnd { param($e) $e.Current.ControlType -eq [System.Windows.Automation.ControlType]::Edit -and $e.Current.Name -eq $labels.Name }
        $nameSet = $false
        if ($null -ne $nameEdit) {
            $pattern = $null
            if ($nameEdit.TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern, [ref]$pattern)) {
                try { $pattern.SetValue($profile.PresetName); Start-Sleep -Milliseconds 300; $nameSet = ($pattern.Current.Value -eq $profile.PresetName) } catch {}
            }
        }
        Check 'the preset name can be written into the dialog' $nameSet
        $createConfirmed = Invoke-NamedPattern $mainHwnd $labels.Create ([System.Windows.Automation.InvokePattern]::Pattern)
        if (-not $createConfirmed) { $createConfirmed = Click-NamedElement $mainHwnd $labels.Create }
        # Creation opens the editor itself. The card behind it shares its title.
        $editorDescriptionPattern = '(?m)^' + [regex]::Escape("Text name='$($labels.PresetEditorDescription)'") + ' '
        $editorDonePattern = '(?m)^' + [regex]::Escape("Button name='$($labels.Done)'") + ' '
        $editorOpened = Wait-Condition {
            $tree = Get-UiaTree $mainHwnd
            ($tree -match $editorDescriptionPattern) -and ($tree -match $editorDonePattern)
        } 20
        Check 'creating the quick preset opens its editor' ($createConfirmed -and $editorOpened)
        if (-not $editorOpened) { throw 'the quick preset editor did not appear' }

        # Ensure the saved Sound mode field participates in the tray scenario.
        $soundModeFieldPattern = '(?m)^' + [regex]::Escape("CheckBox name='$($labels.AmbientModeField)'") + ' '
        $editorTree = Wait-TreeMatch $mainHwnd $soundModeFieldPattern 12
        $fieldCheck = Find-UiaElement $mainHwnd { param($e) $e.Current.ControlType -eq [System.Windows.Automation.ControlType]::CheckBox -and $e.Current.Name -eq $labels.AmbientModeField }
        Add-Log "preset editor opened=$editorOpened sound mode field found=$($null -ne $fieldCheck)"
        Add-Log 'preset editor tree:'
        foreach ($line in ($editorTree -split "`n")) {
            if ($line -match 'CheckBox name=') { Add-Log "  $line" }
        }
        if ($null -ne $fieldCheck) {
            $toggle = $null
            if ($fieldCheck.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$toggle)) {
                Add-Log "sound mode field initial toggle=$($toggle.Current.ToggleState)"
                if ($toggle.Current.ToggleState -ne [System.Windows.Automation.ToggleState]::On) {
                    $clicked = Click-UiaElement $mainHwnd $fieldCheck
                    Add-Log "sound mode field click dispatched=$clicked"
                    $null = Wait-Condition { $state = $null; $element = Find-UiaElement $mainHwnd { param($e) $e.Current.ControlType -eq [System.Windows.Automation.ControlType]::CheckBox -and $e.Current.Name -eq $labels.AmbientModeField }; if ($null -ne $element -and $element.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$state)) { $state.Current.ToggleState -eq [System.Windows.Automation.ToggleState]::On } else { $false } } 5 150
                    $freshAfterClick = Find-UiaElement $mainHwnd { param($e) $e.Current.ControlType -eq [System.Windows.Automation.ControlType]::CheckBox -and $e.Current.Name -eq $labels.AmbientModeField }
                    if ($null -ne $freshAfterClick) {
                        $afterState = $null
                        if ($freshAfterClick.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$afterState) -and $afterState.Current.ToggleState -ne [System.Windows.Automation.ToggleState]::On) {
                            $afterState.Toggle()
                            Start-Sleep -Milliseconds 400
                        }
                    }
                }
            }
        }
        $fieldEnabled = $false
        if ($null -ne $fieldCheck) {
            $freshCheck = Find-UiaElement $mainHwnd { param($e) $e.Current.ControlType -eq [System.Windows.Automation.ControlType]::CheckBox -and $e.Current.Name -eq $labels.AmbientModeField }
            $checkState = $null
            if ($null -ne $freshCheck -and $freshCheck.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$checkState)) {
                $fieldEnabled = $checkState.Current.ToggleState -eq [System.Windows.Automation.ToggleState]::On
            }
        }
        Check 'the quick preset editor enables the confirmed Sound mode field for the preset' $fieldEnabled
        $doneInvoked = Invoke-NamedPattern $mainHwnd $labels.Done ([System.Windows.Automation.InvokePattern]::Pattern)
        if (-not $doneInvoked) { $doneInvoked = Click-NamedElement $mainHwnd $labels.Done }
        $editorClosed = Wait-Condition {
            $tree = Get-UiaTree $mainHwnd
            ($tree -match $createPresetPattern) -and ($tree -notmatch $editorDescriptionPattern) -and ($tree -notmatch $editorDonePattern)
        } 10
        Check 'Done closes the quick preset editor' ($doneInvoked -and $editorClosed)
        if (-not ($doneInvoked -and $editorClosed)) { throw 'Done did not close the quick preset editor' }

        $presetCardPattern = '(?m)^' + [regex]::Escape("Text name='$($profile.PresetName)'") + ' '
        $createdTree = Wait-TreeMatch $mainHwnd $presetCardPattern 20
        $script:presetCreated = $createConfirmed -and ($createdTree -match $presetCardPattern)
        Check 'the quick preset is created and listed on the Quick presets page' $script:presetCreated
        $presetShot = Save-WindowCapture 'preset-created' $mainHwnd
        $overviewInvoked = Invoke-NamedPattern $mainHwnd $labels.Overview ([System.Windows.Automation.InvokePattern]::Pattern)
        if (-not $overviewInvoked) { $overviewInvoked = Click-NamedElement $mainHwnd $labels.Overview }
        $overviewTree = Wait-TreeMatch $mainHwnd ("Slider name='(Sound mode|Режим звука)") 20
        $initialSlider = Read-MainSliderValue $mainHwnd
        Add-Log "confirmed Overview slider before hiding: $initialSlider"
        $script:initialSlider = $initialSlider
        Check 'the main window shows the confirmed sound-mode slider before hiding' ($overviewInvoked -and ($null -ne $initialSlider))
        Check 'the pre-hide Overview shows the initial Noise Canceling position, distinct from Normal (6)' (($null -ne $initialSlider) -and ([Math]::Abs($initialSlider - 6) -ge 0.5))
    }

    # Hide the main window into the notification area through the standard window close message (closeToTray=true).
    Step 'hide main window into notification area'
    $mainWindow = Get-MainWindow $script:appPid $true
    if ($null -eq $mainWindow) { throw 'the main window is not visible before the close' }
    Close-MainWindow $mainWindow.Hwnd
    $hidden = Wait-Condition { $null -eq (Get-MainWindow $script:appPid $true) } 5 100
    Check 'closing the main window with a hosted tray hides it and keeps the app and session alive' ($hidden -and (-not $process.HasExited))
    if (-not $hidden -or $process.HasExited) { Stop-TrayIconCheck 'Closing the main window did not leave OpenSCL4 running in the notification area.' }

    # First real left click on the tray icon: panel opens.
    Step 'first real left click on the tray icon'
    $openedPanel = Show-PanelByTrayClick
    $panelVisible = Wait-Condition { $null -ne (Get-PanelWindow $script:appPid $true) } 3 100
    $panelWindow = Get-PanelWindow $script:appPid $true
    Check 'a real left click on the tray icon opens one visible panel window of the app' ($openedPanel -and $panelVisible -and $null -ne $panelWindow)
    if ($null -eq $panelWindow) { throw 'the tray panel did not open on the first click' }
    $panelHwnd = [long]$panelWindow.Hwnd
    Start-Sleep -Milliseconds 700
    Park-PanelCursor $panelHwnd
    $panelWindow = [TrayNative]::Info($panelHwnd)
    $panelRect = [TrayNative]::Rect($panelHwnd)
    $workArea = [TrayNative]::WorkArea($panelHwnd)
    $taskbarRect = [TrayNative]::Rect([TrayNative]::FindWindowClass('Shell_TrayWnd'))
    $dpi = [TrayNative]::Dpi($mainHwnd)
    $scaleFactor = switch ($ContentScale) { '100' { 1.0 } '110' { 1.1 } '125' { 1.25 } }
    $expectedWidth = 376.0 * $scaleFactor * $dpi / 96.0
    Add-Log "panel first show: rect=($($panelRect.Left),$($panelRect.Top),$($panelRect.Right),$($panelRect.Bottom)) size=$($panelRect.Width)x$($panelRect.Height) exstyle=0x$('{0:X}' -f $panelWindow.ExStyle)"
    Add-Log "work area=($($workArea.Left),$($workArea.Top),$($workArea.Right),$($workArea.Bottom)) taskbar=($($taskbarRect.Left),$($taskbarRect.Top),$($taskbarRect.Right),$($taskbarRect.Bottom)) dpi=$dpi expectedWidth=$expectedWidth"
    $placement = Test-TrayWindowPlacement -PanelRect $panelRect -WorkArea $workArea -Taskbar $taskbarRect -ExpectedWidth $expectedWidth -Tolerance 2
    $style = Test-TrayWindowStyle -ExStyle $panelWindow.ExStyle
    Check 'the panel is the foreground window after the tray click' ([TrayNative]::Foreground() -eq $panelHwnd)
    Check 'the panel is a WS_EX_TOOLWINDOW window without WS_EX_APPWINDOW (no taskbar button or Alt+Tab entry)' $style.ToolWithoutApp
    Check 'the panel stays inside the monitor work area and does not overlap the taskbar' ($placement.InsideWorkArea -and -not $placement.OverlapsTaskbar)
    Check ('the panel width is 376 logical px at content scale ' + $ContentScale + ' %') $placement.WidthMatches

    $panelTree = Get-UiaTree $panelHwnd
    Add-Log 'panel accessibility tree on first show:'
    foreach ($line in ($panelTree -split "`n")) { Add-Log "  $line" }
    $shellPopups = @(Get-ShellPopupsOver $panelHwnd)
    Add-Log "shell tooltip popups overlapping the panel before the panel-open capture: $($shellPopups.Count)"
    Check 'no shell tooltip popup overlaps the panel before its first-show screenshot' ($shellPopups.Count -eq 0)
    $firstShot = Save-WindowCapture 'panel-open' $panelHwnd Panel
    $contentRects = Get-ContentRects $panelHwnd
    $contentFits = Test-TrayContentFitsWindow -PanelRect $panelRect -ContentRects $contentRects -Tolerance 2
    Add-Log "panel content fit on first show: fits=$contentFits window=$($panelRect.Width)x$($panelRect.Height)"
    Check 'the first left click opens the panel at the height its content needs' $contentFits
    if (-not $contentFits) {
        # Keep the run informative on a defective build: hide (real tray click) and show again at the settled
        # layout, record the recovery and continue with the remaining checks. The failure above stays in the log.
        $script:recoveredFromClippedFirstShow = $true
        Add-Log 'first show clipped; recovering by a second real tray click pair for the remaining checks'
        $icon = Get-TrayIcon
        [TrayNative]::Click($icon.Hwnd, [int](($icon.Left + $icon.Right) / 2), [int](($icon.Top + $icon.Bottom) / 2), $false, 0)
        Start-Sleep -Milliseconds 500
        $visibleAgain = Show-PanelByTrayClick
        Start-Sleep -Milliseconds 700
        Park-PanelCursor $panelHwnd
        $panelWindow = [TrayNative]::Info($panelHwnd)
        $panelRect = [TrayNative]::Rect($panelHwnd)
        $panelTree = Get-UiaTree $panelHwnd
        $recoveredShot = Save-WindowCapture 'panel-recovered' $panelHwnd Panel
        $contentRects = Get-ContentRects $panelHwnd
        $contentFits = Test-TrayContentFitsWindow -PanelRect $panelRect -ContentRects $contentRects -Tolerance 2
        Add-Log "panel after recovery: rect=($($panelRect.Left),$($panelRect.Top),$($panelRect.Right),$($panelRect.Bottom)) size=$($panelRect.Width)x$($panelRect.Height) fits=$contentFits"
        Check 'the recovered panel fits its content' ($visibleAgain -and $contentFits)
    } else {
        $null = $firstShot
    }
    $treeChecks = Test-TrayPanelTree -Tree $panelTree -RootLabel $labels.Root -DeviceName $profile.DeviceName -ConnectedLabel $labels.Connected `
        -BatteryLines $profile.Batteries -ModeLabels $profile.Modes -SelectedMode $profile.SelectedMode -AbsentModeLabels $profile.AbsentModes `
        -PresetNames @($profile.PresetName | Where-Object { $_ -ne '' }) -OpenLabel $labels.Open -QuitLabel $labels.Quit `
        -SoundModeLabel $labels.SoundMode -QuickPresetsLabel $labels.QuickPresets
    Add-Log 'panel tree evaluation:'
    Add-Log ("  " + (($treeChecks.PSObject.Properties | ForEach-Object { "$($_.Name)=$($_.Value)" }) -join ' '))
    Check 'the panel accessibility tree names its root and the confirmed device and connection state' ($treeChecks.HasRoot -and $treeChecks.DeviceAndStatus)
    Check 'the panel accessibility tree names every confirmed battery reading' $treeChecks.Batteries
    Check 'the panel accessibility tree offers exactly the supported sound modes and marks the confirmed one' ($treeChecks.Modes -and $treeChecks.AbsentModesAbsent)
    if ($script:presetCreated) {
        Check 'the panel accessibility tree lists the saved quick preset' $treeChecks.Presets
        Check 'the panel accessibility tree offers the Open OpenSCL4 and Quit actions' ($treeChecks.OpenButton -and $treeChecks.QuitButton)
    } else {
        Check 'the connected model without saved presets offers no empty preset group in the panel' $treeChecks.Presets
        Check 'the panel accessibility tree offers the Open OpenSCL4 and Quit actions' ($treeChecks.OpenButton -and $treeChecks.QuitButton)
    }
    Check 'the panel has no LDAC entry on Windows' (-not $treeChecks.HasLdac)
    Check 'the panel accessibility tree carries no MAC-like address or drive path' (-not $treeChecks.HasMacOrDrivePath)
    if ($Device -ne 'A3954') {
        $oldCasePrefix = if ($Language -eq 'ru') { 'Кейс:' } else { 'Case:' }
        Check 'the panel after the target switch shows only the new target, without the previous A3954 name or case battery' (
            ($panelTree -match [regex]::Escape($profile.DeviceName)) -and
            -not ($panelTree -match [regex]::Escape('Liberty 4 Pro')) -and
            -not ($panelTree -match [regex]::Escape($oldCasePrefix)))
    }

    # Escape closes only the panel.
    Step 'Escape closes only the panel'
    Send-PanelKey $panelHwnd 0x1B
    $escaped = Wait-Condition { $null -eq (Get-PanelWindow $script:appPid $true) } 4 100
    Check 'Escape hides the panel while the app stays alive and the main window stays hidden in the tray' ($escaped -and (-not $process.HasExited) -and ($null -eq (Get-MainWindow $script:appPid $true)))

    # Repeated real left click on the tray icon toggles the panel closed.
    Step 'repeated left click on the tray icon hides the panel'
    $reopened = Show-PanelByTrayClick
    Start-Sleep -Milliseconds 800
    Check 'the next real tray click reopens the panel' ($reopened -and ($null -ne (Get-PanelWindow $script:appPid $true)))
    $icon = Get-TrayIcon
    $iconX = [int](($icon.Left + $icon.Right) / 2)
    $iconY = [int](($icon.Top + $icon.Bottom) / 2)
    [TrayNative]::Click($icon.Hwnd, $iconX, $iconY, $false, 0)
    $hiddenByToggle = Wait-Condition { $null -eq (Get-PanelWindow $script:appPid $true) } 4 100
    Check 'a repeated real left click on the tray icon hides the panel only' ($hiddenByToggle -and (-not $process.HasExited) -and ($null -eq (Get-MainWindow $script:appPid $true)))
    if (-not $hiddenByToggle) {
        # Recover if the second click was swallowed by a focus race, keeping the failed check above.
        $null = Show-PanelByTrayClick
        Start-Sleep -Milliseconds 500
    }

    # Reopen for interactive panel checks.
    $openedAgain = if ($null -eq (Get-PanelWindow $script:appPid $true)) { Show-PanelByTrayClick } else { $true }
    Start-Sleep -Milliseconds 800
    $panelWindow = Get-PanelWindow $script:appPid $true
    if ($null -eq $panelWindow) { throw 'the panel could not be reopened for the interactive checks' }
    $panelHwnd = [long]$panelWindow.Hwnd
    Park-PanelCursor $panelHwnd
    $panelRect = [TrayNative]::Rect($panelHwnd)
    $panelTree = Get-UiaTree $panelHwnd
    Add-Log 'panel reopened for interactive checks:'
    Add-Log "  rect=($($panelRect.Left),$($panelRect.Top),$($panelRect.Right),$($panelRect.Bottom)) size=$($panelRect.Width)x$($panelRect.Height) foreground=$([TrayNative]::Foreground())"
    Check 'the reopened panel is foreground and fits its content' (([TrayNative]::Foreground() -eq $panelHwnd) -and (Test-TrayContentFitsWindow -PanelRect $panelRect -ContentRects (Get-ContentRects $panelHwnd)))
    $secondShot = Save-WindowCapture 'panel-reopened' $panelHwnd Panel

    # Tab walk over the panel's own enabled controls, with a visible focus (captured on a focused mode/action).
    Step 'keyboard Tab walk over the panel'
    $expectedFocusables = Get-PanelFocusableButtons $panelHwnd
    Add-Log ('focusable panel buttons: ' + ($expectedFocusables -join ', '))
    $seenFocus = New-Object System.Collections.Generic.List[string]
    $focusLeftApp = $false
    $focusShotSaved = $false
    for ($i = 1; $i -le ($expectedFocusables.Count + 2); $i++) {
        Send-PanelKey $panelHwnd 0x09
        Start-Sleep -Milliseconds 160
        $focused = Get-FocusedInfo $panelHwnd
        if ($null -eq $focused) {
            Add-Log "tab $i focus: the OpenSCL4 panel lost focus"
            $focusLeftApp = $true
            break
        }
        Add-Log "tab $i focus: $($focused.Role) '$($focused.Name)' pid=$($focused.ProcessId)"
        if ($focused.Role -eq 'Button' -and $expectedFocusables -contains $focused.Name) {
            if (-not $seenFocus.Contains($focused.Name)) { $seenFocus.Add($focused.Name) }
            if (-not $focusShotSaved) {
                $focusShot = Save-WindowCapture 'panel-focus' $panelHwnd Panel
                $focusShotSaved = $null -ne $focusShot
            }
        }
    }
    $allReached = ($seenFocus.Count -eq $expectedFocusables.Count)
    foreach ($name in $expectedFocusables) { if (-not $seenFocus.Contains($name)) { $allReached = $false } }
    Check 'Tab moves keyboard focus through every enabled panel control and never leaves the app' ($allReached -and -not $focusLeftApp)
    Check 'the panel draws a keyboard focus state while a control is focused' ($focusShotSaved -eq $true)
    Check 'Tab keeps the panel open and in the foreground' (($null -ne (Get-PanelWindow $script:appPid $true)) -and ([TrayNative]::Foreground() -eq $panelHwnd))

    function Focus-PanelButton([long]$hwnd, [string]$name, [int]$maxTabs = 14) {
        $current = Get-FocusedInfo $hwnd
        if ($null -ne $current -and $current.Role -eq 'Button' -and $current.Name -eq $name) { return $true }
        for ($i = 0; $i -lt $maxTabs; $i++) {
            Send-PanelKey $hwnd 0x09
            Start-Sleep -Milliseconds 140
            $current = Get-FocusedInfo $hwnd
            if ($null -ne $current -and $current.Role -eq 'Button' -and $current.Name -eq $name) { return $true }
        }
        return $false
    }

    if ($profile.HasModes) {
        # Keyboard Space switches from the initial mode to Normal, then a real mouse click on the Noise Canceling
        # tile returns; a child click must not close the panel.
        Step 'panel mode selection by keyboard and real mouse click'
        $firstMode = if ($profile.SelectedMode -ne $labels.Normal) { $labels.Normal } else { $labels.Noise }
        $returnMode = $profile.SelectedMode
        $firstFocused = Focus-PanelButton $panelHwnd $firstMode
        Check "Tab reaches the $firstMode mode tile in the panel" $firstFocused
        Send-PanelKey $panelHwnd 0x20
        $modeConfirmed = Wait-Condition { (Get-PanelToggleState $panelHwnd $firstMode) -eq 'On' -and (Get-PanelToggleState $panelHwnd $returnMode) -eq 'Off' } 12 200
        Check "Space on the focused $firstMode tile switches the confirmed sound mode" $modeConfirmed
        $stillOpen = ($null -ne (Get-PanelWindow $script:appPid $true)) -and ([TrayNative]::Foreground() -eq $panelHwnd)
        Check 'the panel stays open and foreground after the keyboard mode change' $stillOpen
        Park-PanelCursor $panelHwnd
        $modeShot = Save-WindowCapture 'panel-mode-switched' $panelHwnd Panel

        $returnTile = Get-PanelButton $panelHwnd $returnMode
        $returnClicked = if ($null -ne $returnTile) { Click-UiaElement $panelHwnd $returnTile } else { $false }
        $returnConfirmed = Wait-Condition { (Get-PanelToggleState $panelHwnd $returnMode) -eq 'On' -and (Get-PanelToggleState $panelHwnd $firstMode) -eq 'Off' } 12 200
        Check "a real click on the $returnMode child mode tile changes the confirmed mode back" ($returnClicked -and $returnConfirmed)
        Check 'the child-tile click does not close the panel' (($null -ne (Get-PanelWindow $script:appPid $true)) -and ([TrayNative]::Foreground() -eq $panelHwnd))

        if ($script:presetCreated) {
            # Put the mode away from the preset (Normal), then apply the saved preset with Enter from the keyboard.
            $normalTile = Get-PanelButton $panelHwnd $labels.Normal
            $normalClicked = if ($null -ne $normalTile) { Click-UiaElement $panelHwnd $normalTile } else { $false }
            $normalAgain = Wait-Condition { (Get-PanelToggleState $panelHwnd $labels.Normal) -eq 'On' } 12 200
            Check 'the mode can be changed again before applying the preset' ($normalClicked -and $normalAgain)
            Park-PanelCursor $panelHwnd
            $presetFocused = Focus-PanelButton $panelHwnd $profile.PresetName
            Check 'Tab reaches the saved quick preset in the panel' $presetFocused
            Send-PanelKey $panelHwnd 0x0D
            $presetApplied = Wait-Condition {
                (Get-PanelToggleState $panelHwnd $profile.PresetName) -eq 'On' -and
                (Get-PanelToggleState $panelHwnd $labels.Noise) -eq 'On' -and
                (Get-PanelToggleState $panelHwnd $labels.Normal) -eq 'Off'
            } 15 200
            Check 'Enter on the focused quick preset restores the confirmed Noise Canceling mode and marks the preset' $presetApplied
            $errorText = if ($Language -eq 'ru') { 'Не удалось применить команду' } else { 'The command could not be applied' }
            $appliedTree = Get-UiaTree $panelHwnd
            Check 'the preset application shows no failure notice in the panel' (-not ($appliedTree -match [regex]::Escape($errorText)))
            Park-PanelCursor $panelHwnd
            $presetShot2 = Save-WindowCapture 'panel-preset-applied' $panelHwnd Panel
            $appliedMode = Get-PanelToggleState $panelHwnd $labels.Noise
            Add-Log "panel confirmed mode after preset: Noise Canceling toggle=$appliedMode; preset toggle=$(Get-PanelToggleState $panelHwnd $profile.PresetName)"
            # Leave a confirmed state different from the pre-hide initial one (Normal, slider position 6) so the
            # restored main window must show a new state instead of trivially matching the initial value.
            $finalTile = Get-PanelButton $panelHwnd $labels.Normal
            $finalClicked = if ($null -ne $finalTile) { Click-UiaElement $panelHwnd $finalTile } else { $false }
            $normalBeforeOpen = Wait-Condition { (Get-PanelToggleState $panelHwnd $labels.Normal) -eq 'On' -and (Get-PanelToggleState $panelHwnd $labels.Noise) -eq 'Off' } 12 200
            Check 'the panel leaves a confirmed Normal mode different from the pre-hide state before Open' ($finalClicked -and $normalBeforeOpen)
            Add-Log 'panel confirmed mode before Open: Normal (expected main slider position 6)'
        }
    } elseif (-not $profile.HasModes) {
        Check 'a model without sound modes shows no Sound mode section in the panel' (-not ($panelTree -match ("Group name='" + [regex]::Escape($labels.SoundMode) + "'")))
    }

    # The panel's Open button restores the hidden main window; the main window reads the same confirmed state.
    Step 'panel Open button restores the main window'
    $openButton = Get-PanelButton $panelHwnd $labels.Open
    $openClicked = if ($null -ne $openButton) { Click-UiaElement $panelHwnd $openButton } else { $false }
    $mainShown = Wait-Condition { $null -ne (Get-MainWindow $script:appPid $true) } 5 100
    Start-Sleep -Milliseconds 600
    $mainWindow = Get-MainWindow $script:appPid $true
    Check 'the panel Open OpenSCL4 button restores the hidden main window and closes the panel' ($openClicked -and $mainShown -and ($null -eq (Get-PanelWindow $script:appPid $true)))
    Check 'the restored main window is foreground and the app stays alive' (($null -ne $mainWindow) -and ([TrayNative]::Foreground() -eq $mainWindow.Hwnd) -and (-not $process.HasExited))
    if ($null -ne $mainWindow) {
        $mainHwnd = [long]$mainWindow.Hwnd
        if ($Device -eq 'A3954') {
            $treeAfterOpen = Wait-TreeMatch $mainHwnd ("Slider name='(Sound mode|Режим звука)") 12
            $sliderAfterOpen = Read-MainSliderValue $mainHwnd
            Add-Log "confirmed Overview slider: pre-hide initial=$($script:initialSlider); after Open=$sliderAfterOpen; expected new Normal position=6"
            Check 'the fresh main window shows the new confirmed Normal mode (slider 6), different from the pre-hide position' (
                ($null -ne $sliderAfterOpen) -and ($null -ne $script:initialSlider) -and
                ([Math]::Abs($sliderAfterOpen - 6) -lt 0.01) -and ([Math]::Abs($script:initialSlider - 6) -ge 0.5))
            $openShot = Save-WindowCapture 'main-after-open' $mainHwnd
            # LDAC must remain available on the supported device pages while the Windows tray never offers it.
            Assert-MainLdacControls $mainHwnd $Device
        } else {
            $mainAfterOpen = Get-UiaTree $mainHwnd
            Check 'the restored main window still shows the confirmed device' ($mainAfterOpen -match [regex]::Escape($profile.DeviceName) -or $mainAfterOpen -match [regex]::Escape($Device))
            $openShot = Save-WindowCapture 'main-after-open' $mainHwnd
            if ($Device -eq 'A3062') {
                # A3062 supports LDAC; open Overview from the restored My devices page and verify the same positive
                # controls as on A3954. A3949 has no LDAC feature and has no positive LDAC check.
                $overviewInvokedAfterOpen = Invoke-NamedPattern $mainHwnd $labels.Overview ([System.Windows.Automation.InvokePattern]::Pattern)
                if (-not $overviewInvokedAfterOpen) { $overviewInvokedAfterOpen = Click-NamedElement $mainHwnd $labels.Overview }
                $overviewLoaded = Wait-TreeMatch $mainHwnd ("Button name='LDAC'") 15
                $overviewForLdac = ($overviewLoaded -match "Button name='LDAC'")
                Add-Log "A3062 main window Overview for the LDAC check: invoked=$overviewInvokedAfterOpen loaded=$overviewForLdac"
                if ($overviewInvokedAfterOpen -and $overviewForLdac) {
                    Assert-MainLdacControls $mainHwnd $Device
                } else {
                    Check 'the Overview quick toggle still offers LDAC for the supported A3062 device' $false
                    Check 'the Sound and effects page on the tested path still offers the enabled LDAC control for the supported A3062 device' $false
                }
            }
        }
    }

    # Outside click on the main window (title bar) closes only the panel.
    Step 'outside click closes only the panel'
    $reopenedForOutside = Show-PanelByTrayClick
    Start-Sleep -Milliseconds 700
    Check 'the panel opens over the visible main window' ($reopenedForOutside -and ($null -ne (Get-PanelWindow $script:appPid $true)))
    if ($null -ne $mainWindow) {
        $mainInfo = [TrayNative]::Info($mainWindow.Hwnd)
        $safeX = $mainInfo.Left + [int]($mainInfo.Width / 3)
        $safeY = $mainInfo.Top + 18
        Add-Log "outside click target: main window title bar at $safeX,$safeY (away from the window buttons)"
        Assert-TrayAppWindow $mainInfo.Hwnd -MainOnly
        [TrayNative]::Click($mainInfo.Hwnd, $safeX, $safeY, $false, 0)
        $outsideHidden = Wait-Condition { $null -eq (Get-PanelWindow $script:appPid $true) } 4 100
        $mainStillVisible = $null -ne (Get-MainWindow $script:appPid $true)
        Check 'a real click outside the panel hides only the panel, keeping the main window visible and the app alive' ($outsideHidden -and $mainStillVisible -and (-not $process.HasExited))
        Check 'the main window holds the foreground after the outside click' ([TrayNative]::Foreground() -eq $mainInfo.Hwnd)
    }

    # A second start of the app restores the hidden main window and opens no second session.
    Step 'second launch restores the hidden main window'
    $mainWindow = Get-MainWindow $script:appPid $true
    if ($null -ne $mainWindow) {
        Close-MainWindow $mainWindow.Hwnd
        $hiddenAgain = Wait-Condition { $null -eq (Get-MainWindow $script:appPid $true) } 5 100
        Check 'the main window can be hidden into the tray again before the second launch' $hiddenAgain
    }
    $second = if ($Mode -eq 'release') { Start-Process -FilePath $ExePath -PassThru -NoNewWindow } else { Start-Process -FilePath $ExePath -ArgumentList $pilotArgs -PassThru -NoNewWindow }
    $script:createdProcesses.Add($second)
    $secondExited = $second.WaitForExit(20000)
    Check 'the second app launch exits on its own without opening a second window' ($secondExited -and $second.ExitCode -eq 0)
    $restoredByLaunch = Wait-Condition { $null -ne (Get-MainWindow $script:appPid $true) } 8 150
    Check 'the second launch restores the hidden main window in the one running app' ($restoredByLaunch -and (-not $process.HasExited))
    Start-Sleep -Milliseconds 500
    $mainWindow = Get-MainWindow $script:appPid $true
    if ($null -ne $mainWindow) { Check 'the restored window is foreground after the second launch' ([TrayNative]::Foreground() -eq $mainWindow.Hwnd) }

    # Right-click opens the native Windows system menu (#32768 popup owned by the app process).
    Step 'native right-click menu'
    $menuOpenTried = $false
    $menuHwnd = [long]0
    for ($attempt = 0; $attempt -lt 3 -and $menuHwnd -eq 0; $attempt++) {
        $icon = Get-TrayIcon
        [TrayNative]::Click($icon.Hwnd, [int](($icon.Left + $icon.Right) / 2), [int](($icon.Top + $icon.Bottom) / 2), $true, 0)
        $menuOpenTried = $true
        Start-Sleep -Milliseconds 900
        $menuHwnd = [long][TrayNative]::MenuWindow($script:appPid)
    }
    Check 'a real right click on the tray icon opens the native popup menu window of the app' ($menuOpenTried -and $menuHwnd -ne 0)
    if ($menuHwnd -ne 0) {
        $menuBounds = [TrayNative]::Rect($menuHwnd)
        Add-Log "native menu window: hwnd=0x$('{0:X}' -f $menuHwnd) rect=($($menuBounds.Left),$($menuBounds.Top),$($menuBounds.Right),$($menuBounds.Bottom)) foreground=$([TrayNative]::Foreground())"
        $menuEntries = [TrayNative]::ReadMenu($menuHwnd)
        Add-Log 'native menu entries read with MN_GETHMENU/GetMenuStringW:'
        foreach ($entry in $menuEntries) {
            Add-Log ("  " + ('  ' * $entry.Depth) + "i=$($entry.Index) depth=$($entry.Depth) enabled=$($entry.Enabled) submenu=$($entry.IsSubmenu) id=0x$('{0:X}' -f $entry.Id) title='$($entry.Title)' rect=$($entry.HasRect)")
        }
        # UIA observation of the popup window itself. Windows exposes the #32768 popup as an empty Pane here.
        $menuElement = [System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]$menuHwnd)
        $menuDescendants = $menuElement.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
        Add-Log "UIA view of native menu popup: process=$($menuElement.Current.ProcessId) class=$($menuElement.Current.ClassName) type=$($menuElement.Current.ControlType.ProgrammaticName) descendants=$($menuDescendants.Count)"
        Check 'UIA identifies the native menu popup window as a window of the app process' ($menuElement.Current.ProcessId -eq [int]$script:appPid)
        $menuEval = Test-TrayNativeMenu -Items $menuEntries -DeviceName $profile.DeviceName -ConnectedWord $labels.Connected `
            -SoundModeWord $labels.SoundMode -QuickPresetsWord $labels.QuickPresets -NoPresetsWord $labels.NoPresets `
            -OpenLabel $labels.Open -QuitLabel $labels.Quit -ModeLabels $profile.Modes -AbsentModeLabels $profile.AbsentModes -PresetName $profile.PresetName
        Add-Log ('native menu evaluation: ' + (($menuEval.PSObject.Properties | Where-Object { $_.Name -notmatch 'Titles' } | ForEach-Object { "$($_.Name)=$($_.Value)" }) -join ' '))
        Check 'the native tray menu lists the confirmed device and connection word' $menuEval.DeviceStatus
        Check 'the native tray menu shows the confirmed battery line' $menuEval.BatteryLine
        if ($Device -ne 'A3954') {
            $menuTitles = (@($menuEntries | ForEach-Object { $_.Title }) -join "`n")
            $oldCaseTitle = if ($Language -eq 'ru') { 'Кейс' } else { 'Case' }
            Check 'the native menu after the target switch shows only the new target, without the previous A3954 name or case battery' (
                ($menuTitles -match [regex]::Escape($profile.DeviceName)) -and
                -not ($menuTitles -match [regex]::Escape('Liberty 4 Pro')) -and
                -not ($menuTitles -match ("(?m)^" + [regex]::Escape($oldCaseTitle) + ':')))
        }
        if ($profile.HasModes) {
            Check 'the native tray menu offers the Sound mode submenu with every supported mode and no unsupported one' ($menuEval.ModesMenu -and $menuEval.ModesPresent -and $menuEval.AbsentModesAbsent)
        } else {
            Check 'the native tray menu offers no Sound mode submenu or ANC entry for a model without sound modes' (-not $menuEval.ModesMenu -and $menuEval.ModesPresent -and $menuEval.AbsentModesAbsent)
        }
        if ($script:presetCreated) {
            Check 'the native tray menu offers Quick presets with the saved preset' ($menuEval.PresetsMenu -and $menuEval.PresetPresent)
        } else {
            Check 'the native tray menu offers Quick presets with its no-presets entry' ($menuEval.PresetsMenu -and $menuEval.PresetPresent)
        }
        Check 'the native tray menu offers Open OpenSCL4 and Quit' ($menuEval.OpenItem -and $menuEval.QuitItem)
        Check 'the native tray menu has no LDAC item on Windows' (-not $menuEval.HasLdac)
        $menuShot = Save-WindowCapture 'menu' $menuHwnd Menu
        Dismiss-NativeTrayMenu $menuHwnd
        $menuClosed = Wait-Condition { [TrayNative]::MenuWindow($script:appPid) -eq 0 } 4 100
        Check 'Escape closes the native tray menu and keeps the app alive' ($menuClosed -and (-not $process.HasExited))
    } else {
        Check 'the native tray menu is readable after the right click' $false
    }

    # Menu Open item restores the hidden main window (second explicit route).
    Step 'native menu Open item restores the hidden main window'
    $mainWindow = Get-MainWindow $script:appPid $true
    if ($null -ne $mainWindow) {
        Close-MainWindow $mainWindow.Hwnd
        $hiddenForMenu = Wait-Condition { $null -eq (Get-MainWindow $script:appPid $true) } 5 100
        Check 'the main window is hidden into the tray before the menu Open item' $hiddenForMenu
    }
    $menuHwnd2 = [long]0
    for ($attempt = 0; $attempt -lt 3 -and $menuHwnd2 -eq 0; $attempt++) {
        $icon = Get-TrayIcon
        [TrayNative]::Click($icon.Hwnd, [int](($icon.Left + $icon.Right) / 2), [int](($icon.Top + $icon.Bottom) / 2), $true, 0)
        Start-Sleep -Milliseconds 900
        $menuHwnd2 = [long][TrayNative]::MenuWindow($script:appPid)
    }
    Check 'the native tray menu opens again for its Open item' ($menuHwnd2 -ne 0)
    if ($menuHwnd2 -ne 0) {
        $entries2 = [TrayNative]::ReadMenu($menuHwnd2)
        $openEntry = $entries2 | Where-Object { $_.Depth -eq 0 -and $_.Title.Trim() -eq $labels.Open -and $_.Enabled -and $_.HasRect } | Select-Object -First 1
        if ($null -ne $openEntry) {
            Click-NativeTrayMenuEntry $menuHwnd2 $openEntry
            $menuRestored = Wait-Condition { $null -ne (Get-MainWindow $script:appPid $true) } 5 100
            Check 'a real click on the native menu Open OpenSCL4 item restores the hidden main window' $menuRestored
            # The native menu relinquishes foreground asynchronously. Observe the actual
            # transition without activating the window on the harness's behalf.
            $focused = Wait-Condition {
                $restored = Get-MainWindow $script:appPid $true
                ($null -ne $restored) -and ([TrayNative]::Foreground() -eq $restored.Hwnd) -and ($null -eq (Get-PanelWindow $script:appPid $true))
            } 5 100
            Check 'the menu-closed main window is foreground and no panel stays open' $focused
            $mainWindow = Get-MainWindow $script:appPid $true
            if ($null -ne $mainWindow) {
                $menuOpenShot = Save-WindowCapture 'main-after-menu-open' ([long]$mainWindow.Hwnd)
            }
        } else {
            Check 'a real click on the native menu Open OpenSCL4 item restores the hidden main window' $false
            Dismiss-NativeTrayMenu $menuHwnd2
        }
    }

    if ($Device -eq 'A3954') {
        # Tray-item settings live in the shared Settings page. Turning battery, sound mode and quick presets off
        # must take effect without restarting the app: the same panel and native menu lose exactly those sections
        # and keep Open and Quit reachable.
        Step 'tray-item settings hide sections without restarting the app'
        $mainWindow = Get-MainWindow $script:appPid $true
        if ($null -ne $mainWindow) {
            $mainHwnd = [long]$mainWindow.Hwnd
            Activate-MainWindow $mainHwnd
            $settingsClicked = Invoke-NamedPattern $mainHwnd $labels.Settings ([System.Windows.Automation.InvokePattern]::Pattern)
            if (-not $settingsClicked) { $settingsClicked = Click-NamedElement $mainHwnd $labels.Settings }
            $settingsLoaded = Wait-TreeMatch $mainHwnd ("name='" + [regex]::Escape($labels.Appearance) + "'|CheckBox name='" + [regex]::Escape($labels.Battery) + "'") 12
            $foundCheckboxes = $false
            for ($settingsScroll = 0; $settingsScroll -lt 14; $settingsScroll++) {
                $settingsTree = Get-UiaTree $mainHwnd
                if (($settingsTree -match ("CheckBox name='" + [regex]::Escape($labels.Battery) + "'")) -and
                    ($settingsTree -match ("CheckBox name='" + [regex]::Escape($labels.SoundMode) + "'")) -and
                    ($settingsTree -match ("CheckBox name='" + [regex]::Escape($labels.Airplane) + "'")) -and
                    ($settingsTree -match ("CheckBox name='" + [regex]::Escape($labels.QuickPresets) + "'"))) {
                    $foundCheckboxes = $true
                    break
                }
                Scroll-MainWindow $mainHwnd 1
            }
            Check 'the Settings page offers the tray-item choices for battery, sound mode, airplane mode and quick presets' ($settingsClicked -and $foundCheckboxes)
            if ($foundCheckboxes) {
                $settingsTree = Get-UiaTree $mainHwnd
                Check 'the Settings page tray-item choices omit LDAC on Windows' (-not ($settingsTree -match "CheckBox name='LDAC'"))
                $airplaneDefaultOn = $false
                $airplaneBox = Find-UiaElement $mainHwnd { param($e) $e.Current.ControlType -eq [System.Windows.Automation.ControlType]::CheckBox -and $e.Current.Name -eq $labels.Airplane }
                if ($null -ne $airplaneBox) {
                    $airplaneToggle = $null
                    if ($airplaneBox.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$airplaneToggle)) {
                        $airplaneDefaultOn = $airplaneToggle.Current.ToggleState -eq [System.Windows.Automation.ToggleState]::On
                    }
                }
                Check 'the Settings page publishes the optional Airplane Mode tray choice checked by default' $airplaneDefaultOn
                $settingsShot = Save-WindowCapture 'settings-tray-choices' $mainHwnd

                Step 'turning the optional Airplane Mode tray item off and on without restarting the app'
                $airplaneOffSaved = Set-TrayItemCheckBoxState $mainHwnd $labels.Airplane $false 'airplaneMode' $configFile
                Check 'the optional Airplane Mode tray choice saves off without a restart' $airplaneOffSaved
                Close-MainWindow $mainHwnd
                $hiddenForAirplane = Wait-Condition { $null -eq (Get-MainWindow $script:appPid $true) } 5 100
                $openedAirplane = Show-PanelByTrayClick
                Start-Sleep -Milliseconds 900
                $airplanePanel = Get-PanelWindow $script:appPid $true
                Check 'the panel opens after turning the Airplane Mode tray choice off' ($hiddenForAirplane -and $openedAirplane -and ($null -ne $airplanePanel))
                $airplaneModes = @($labels.Noise, $labels.Transparency, $labels.Normal)
                $airplanePresetNames = @($profile.PresetName | Where-Object { $_ -ne '' })
                if ($null -ne $airplanePanel) {
                    $airplanePanelHwnd = [long]$airplanePanel.Hwnd
                    Park-PanelCursor $airplanePanelHwnd
                    $airplanePanelTree = Get-UiaTree $airplanePanelHwnd
                    Add-Log 'panel tree with the Airplane Mode tray choice off:'
                    foreach ($line in ($airplanePanelTree -split "`n")) { Add-Log "  $line" }
                    $null = Save-WindowCapture 'panel-airplane-hidden' $airplanePanelHwnd Panel
                    $airplanePanelEval = Test-TrayPanelTree -Tree $airplanePanelTree -RootLabel $labels.Root -DeviceName $profile.DeviceName -ConnectedLabel $labels.Connected `
                        -BatteryLines $profile.Batteries -ModeLabels $airplaneModes -SelectedMode $labels.Normal -AbsentModeLabels @($labels.Airplane) `
                        -PresetNames $airplanePresetNames -OpenLabel $labels.Open -QuitLabel $labels.Quit -SoundModeLabel $labels.SoundMode -QuickPresetsLabel $labels.QuickPresets
                    Add-Log ('panel with Airplane Mode off: ' + (($airplanePanelEval.PSObject.Properties | ForEach-Object { "$($_.Name)=$($_.Value)" }) -join ' '))
                    Check 'with Airplane Mode off the panel keeps the other three modes, the confirmed selected Normal mode and its preset, and drops Airplane Mode' (
                        $airplanePanelEval.DeviceAndStatus -and $airplanePanelEval.Batteries -and $airplanePanelEval.Modes -and
                        $airplanePanelEval.AbsentModesAbsent -and $airplanePanelEval.Presets -and $airplanePanelEval.OpenButton -and $airplanePanelEval.QuitButton)
                    Send-PanelKey $airplanePanelHwnd 0x1B
                    $null = Wait-Condition { $null -eq (Get-PanelWindow $script:appPid $true) } 4 100
                }
                $menuAirplaneHwnd = Get-OpenNativeTrayMenu
                Check 'the native tray menu opens with the Airplane Mode tray choice off' ($menuAirplaneHwnd -ne 0)
                if ($menuAirplaneHwnd -ne 0) {
                    $entriesAirplaneOff = [TrayNative]::ReadMenu($menuAirplaneHwnd)
                    Add-Log 'native menu entries with the Airplane Mode tray choice off:'
                    foreach ($entry in $entriesAirplaneOff) { Add-Log ("  " + ('  ' * $entry.Depth) + "enabled=$($entry.Enabled) submenu=$($entry.IsSubmenu) title='$($entry.Title)'") }
                    $menuAirplaneEval = Test-TrayNativeMenu -Items $entriesAirplaneOff -DeviceName $profile.DeviceName -ConnectedWord $labels.Connected -SoundModeWord $labels.SoundMode -QuickPresetsWord $labels.QuickPresets -NoPresetsWord $labels.NoPresets -OpenLabel $labels.Open -QuitLabel $labels.Quit -ModeLabels $airplaneModes -AbsentModeLabels @($labels.Airplane) -PresetName $profile.PresetName
                    Add-Log ('native menu with Airplane Mode off: ' + (($menuAirplaneEval.PSObject.Properties | Where-Object { $_.Name -notmatch 'Titles' } | ForEach-Object { "$($_.Name)=$($_.Value)" }) -join ' '))
                    Check 'with Airplane Mode off the native menu keeps the other three modes and its preset, and drops only Airplane Mode' (
                        $menuAirplaneEval.DeviceStatus -and $menuAirplaneEval.BatteryLine -and $menuAirplaneEval.ModesMenu -and $menuAirplaneEval.ModesPresent -and
                        $menuAirplaneEval.AbsentModesAbsent -and $menuAirplaneEval.PresetsMenu -and $menuAirplaneEval.PresetPresent -and
                        $menuAirplaneEval.OpenItem -and $menuAirplaneEval.QuitItem -and -not $menuAirplaneEval.HasLdac)
                    $null = Save-WindowCapture 'menu-airplane-hidden' $menuAirplaneHwnd Menu
                    Dismiss-NativeTrayMenu $menuAirplaneHwnd
                    $null = Wait-Condition { [TrayNative]::MenuWindow($script:appPid) -eq 0 } 4 100
                }
                $mainRestoredForAirplane = Show-MainWindowFromPanel
                $mainWindow = if ($mainRestoredForAirplane) { Get-MainWindow $script:appPid $true } else { $null }
                $airplaneRestoredSaved = $false
                if ($null -ne $mainWindow) {
                    $mainHwnd = [long]$mainWindow.Hwnd
                    Activate-MainWindow $mainHwnd
                    $foundAirplaneAgain = $false
                    for ($settingsScroll2 = 0; $settingsScroll2 -lt 14; $settingsScroll2++) {
                        $settingsTree2 = Get-UiaTree $mainHwnd
                        if (($settingsTree2 -match ("CheckBox name='" + [regex]::Escape($labels.Airplane) + "'")) -and
                            ($settingsTree2 -match ("CheckBox name='" + [regex]::Escape($labels.Battery) + "'"))) { $foundAirplaneAgain = $true; break }
                        Scroll-MainWindow $mainHwnd 1
                    }
                    if ($foundAirplaneAgain) { $airplaneRestoredSaved = Set-TrayItemCheckBoxState $mainHwnd $labels.Airplane $true 'airplaneMode' $configFile }
                }
                Check 'the optional Airplane Mode tray choice can be enabled again and saves true without restart' ($mainRestoredForAirplane -and $airplaneRestoredSaved)
                Close-MainWindow $mainHwnd
                $hiddenForRestored = Wait-Condition { $null -eq (Get-MainWindow $script:appPid $true) } 5 100
                $openedRestored = Show-PanelByTrayClick
                Start-Sleep -Milliseconds 900
                $restoredPanel = Get-PanelWindow $script:appPid $true
                Check 'the panel opens after enabling the Airplane Mode tray choice again' ($hiddenForRestored -and $openedRestored -and ($null -ne $restoredPanel))
                if ($null -ne $restoredPanel) {
                    $restoredPanelHwnd = [long]$restoredPanel.Hwnd
                    Park-PanelCursor $restoredPanelHwnd
                    $restoredPanelTree = Get-UiaTree $restoredPanelHwnd
                    Add-Log 'panel tree after enabling the Airplane Mode tray choice again:'
                    foreach ($line in ($restoredPanelTree -split "`n")) { Add-Log "  $line" }
                    $null = Save-WindowCapture 'panel-airplane-restored' $restoredPanelHwnd Panel
                    $restoredPanelEval = Test-TrayPanelTree -Tree $restoredPanelTree -RootLabel $labels.Root -DeviceName $profile.DeviceName -ConnectedLabel $labels.Connected `
                        -BatteryLines $profile.Batteries -ModeLabels $profile.Modes -SelectedMode $labels.Normal -AbsentModeLabels $profile.AbsentModes `
                        -PresetNames $airplanePresetNames -OpenLabel $labels.Open -QuitLabel $labels.Quit -SoundModeLabel $labels.SoundMode -QuickPresetsLabel $labels.QuickPresets
                    Check 'enabling the Airplane Mode tray choice again restores the panel modes exactly as this path offers them' (
                        $restoredPanelEval.Modes -and $restoredPanelEval.AbsentModesAbsent -and $restoredPanelEval.Batteries -and
                        $restoredPanelEval.Presets -and $restoredPanelEval.OpenButton -and $restoredPanelEval.QuitButton)
                    Send-PanelKey $restoredPanelHwnd 0x1B
                    $null = Wait-Condition { $null -eq (Get-PanelWindow $script:appPid $true) } 4 100
                }
                $menuRestoredHwnd = Get-OpenNativeTrayMenu
                if ($menuRestoredHwnd -ne 0) {
                    $entriesRestored = [TrayNative]::ReadMenu($menuRestoredHwnd)
                    Add-Log 'native menu after enabling the Airplane Mode tray choice again:'
                    foreach ($entry in $entriesRestored) { Add-Log ("  " + ('  ' * $entry.Depth) + "enabled=$($entry.Enabled) submenu=$($entry.IsSubmenu) title='$($entry.Title)'") }
                    $menuRestoredEval = Test-TrayNativeMenu -Items $entriesRestored -DeviceName $profile.DeviceName -ConnectedWord $labels.Connected -SoundModeWord $labels.SoundMode -QuickPresetsWord $labels.QuickPresets -NoPresetsWord $labels.NoPresets -OpenLabel $labels.Open -QuitLabel $labels.Quit -ModeLabels $profile.Modes -AbsentModeLabels $profile.AbsentModes -PresetName $profile.PresetName
                    Check 'enabling the Airplane Mode tray choice again restores the native menu modes exactly as this path offers them' ($menuRestoredEval.ModesMenu -and $menuRestoredEval.ModesPresent -and $menuRestoredEval.AbsentModesAbsent -and $menuRestoredEval.DeviceStatus -and $menuRestoredEval.PresetPresent)
                    $null = Save-WindowCapture 'menu-airplane-restored' $menuRestoredHwnd Menu
                    Dismiss-NativeTrayMenu $menuRestoredHwnd
                    $null = Wait-Condition { [TrayNative]::MenuWindow($script:appPid) -eq 0 } 4 100
                }
                $backToMain = Show-MainWindowFromPanel
                $mainWindow = if ($backToMain) { Get-MainWindow $script:appPid $true } else { $null }
                if ($null -ne $mainWindow) {
                    $mainHwnd = [long]$mainWindow.Hwnd
                    Activate-MainWindow $mainHwnd
                    $null = Wait-Condition { (Get-UiaTree $mainHwnd) -match ("CheckBox name='" + [regex]::Escape($labels.Battery) + "'") } 10 200
                }
                Check 'the main window returns to Settings after the Airplane Mode toggle checks' ($null -ne $mainWindow)
                $allDisabledSaved = $true
                foreach ($item in @(@{ Label = $labels.Battery; Key = 'battery' }, @{ Label = $labels.SoundMode; Key = 'modes' }, @{ Label = $labels.QuickPresets; Key = 'presets' })) {
                    $savedOff = $false
                    for ($toggleAttempt = 0; $toggleAttempt -lt 2 -and -not $savedOff; $toggleAttempt++) {
                        $checkBox = Find-UiaElement $mainHwnd { param($e) $e.Current.ControlType -eq [System.Windows.Automation.ControlType]::CheckBox -and $e.Current.Name -eq $item.Label }
                        $toggle = $null
                        if ($null -ne $checkBox -and $checkBox.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$toggle) -and $toggle.Current.ToggleState -eq [System.Windows.Automation.ToggleState]::On) {
                            $toggle.Toggle()
                            Start-Sleep -Milliseconds 350
                        }
                        $savedOff = Wait-Condition { (Get-Content -LiteralPath $configFile -Raw) -match ("(?m)^" + $item.Key + " = false\s*$") } 8 150
                        if (-not $savedOff) { Start-Sleep -Milliseconds 500 }
                    }
                    if (-not $savedOff) {
                        $allDisabledSaved = $false
                        Add-Log ("config after failed save of $($item.Key): " + ((Get-Content -LiteralPath $configFile -Raw) -replace "\r?\n", ' | '))
                    }
                    Add-Log "tray item $($item.Label) saved off=$savedOff"
                }
                Check 'the tray-item choices save off without a restart' $allDisabledSaved
                Start-Sleep -Milliseconds 500
                Close-MainWindow $mainHwnd
                $hiddenForDisabled = Wait-Condition { $null -eq (Get-MainWindow $script:appPid $true) } 5 100
                $openedDisabled = Show-PanelByTrayClick
                Start-Sleep -Milliseconds 900
                $disabledPanel = Get-PanelWindow $script:appPid $true
                Check 'the panel opens after the sections were turned off' ($hiddenForDisabled -and $openedDisabled -and ($null -ne $disabledPanel))
                if ($null -ne $disabledPanel) {
                    $disabledPanelHwnd = [long]$disabledPanel.Hwnd
                    Park-PanelCursor $disabledPanelHwnd
                    $disabledTree = Get-UiaTree $disabledPanelHwnd
                    Add-Log 'panel tree with every tray section disabled:'
                    foreach ($line in ($disabledTree -split "`n")) { Add-Log "  $line" }
                    $disabledPanelShot = Save-WindowCapture 'panel-sections-disabled' $disabledPanelHwnd Panel
                    $batteryTextPattern = [regex]::Escape($profile.Batteries[0])
                    Check 'turning the tray-item choices off removes the battery, sound mode and preset sections from the panel' (
                        ($disabledTree -match ("Group name='" + [regex]::Escape($labels.Root) + "'")) -and
                        ($disabledTree -match ("Button name='" + [regex]::Escape($labels.Open) + "'")) -and
                        ($disabledTree -match ("Button name='" + [regex]::Escape($labels.Quit) + "'")) -and
                        -not ($disabledTree -match ("Group name='" + [regex]::Escape($labels.SoundMode) + "'")) -and
                        -not ($disabledTree -match ("Group name='" + [regex]::Escape($labels.QuickPresets) + "'")) -and
                        -not ($disabledTree -match ("Text name='" + $batteryTextPattern + "'")) -and
                        -not ($disabledTree -match '%'))
                    Send-PanelKey $disabledPanelHwnd 0x1B
                    $null = Wait-Condition { $null -eq (Get-PanelWindow $script:appPid $true) } 4 100
                }
                $menuHwndDisabled = [long]0
                for ($attempt = 0; $attempt -lt 3 -and $menuHwndDisabled -eq 0; $attempt++) {
                    $icon = Get-TrayIcon
                    [TrayNative]::Click($icon.Hwnd, [int](($icon.Left + $icon.Right) / 2), [int](($icon.Top + $icon.Bottom) / 2), $true, 0)
                    Start-Sleep -Milliseconds 900
                    $menuHwndDisabled = [long][TrayNative]::MenuWindow($script:appPid)
                }
                Check 'the native tray menu opens with the sections disabled' ($menuHwndDisabled -ne 0)
                if ($menuHwndDisabled -ne 0) {
                    $entriesDisabled = [TrayNative]::ReadMenu($menuHwndDisabled)
                    Add-Log 'native menu entries with sections disabled:'
                    foreach ($entry in $entriesDisabled) {
                        Add-Log ("  " + ('  ' * $entry.Depth) + "enabled=$($entry.Enabled) submenu=$($entry.IsSubmenu) title='$($entry.Title)'")
                    }
                    $disabledTitles = @($entriesDisabled | Where-Object { $_.Depth -eq 0 -and $_.Title.Trim() -ne '' } | ForEach-Object { $_.Title.Trim() })
                    $hasDeviceLine = @($disabledTitles | Where-Object { $_ -eq "$($profile.DeviceName) · $($labels.Connected)" }).Count -ge 1
                    $hasOpenLine = @($disabledTitles | Where-Object { $_ -eq $labels.Open }).Count -ge 1
                    $hasQuitLine = @($disabledTitles | Where-Object { $_ -eq $labels.Quit }).Count -ge 1
                    $sectionsGone = @($entriesDisabled | Where-Object { $_.Depth -gt 0 -or $_.IsSubmenu -or $_.Title -match '%' -or $_.Title -match [regex]::Escape($labels.SoundMode) -or $_.Title -match [regex]::Escape($labels.QuickPresets) }).Count -eq 0
                    $disabledMenuShot = Save-WindowCapture 'menu-sections-disabled' $menuHwndDisabled Menu
                    Check 'turning the tray-item choices off removes the battery, sound mode and preset entries from the native menu without restart' ($hasDeviceLine -and $hasOpenLine -and $hasQuitLine -and $sectionsGone)
                    Check 'the native menu with disabled sections still has no LDAC item' (-not (($entriesDisabled | ForEach-Object { $_.Title }) -join "`n" -match '(?i)\bLDAC\b'))
                    Dismiss-NativeTrayMenu $menuHwndDisabled
                    $null = Wait-Condition { [TrayNative]::MenuWindow($script:appPid) -eq 0 } 4 100
                }
            }
        } else {
            Check 'the Settings page offers the tray-item choices for battery, sound mode, airplane mode and quick presets' $false
        }
    }

    # Explicit Quit: panel button or native menu Quit. The process must leave on its own (never killed by the harness).
    Step "explicit Quit via $EndWith"
    $aliveBeforeQuit = -not $process.HasExited
    $quitStarted = $false
    if ($EndWith -eq 'panel') {
        if ($null -eq (Get-PanelWindow $script:appPid $true)) {
            $null = Show-PanelByTrayClick
            Start-Sleep -Milliseconds 800
        }
        $panelWindow = Get-PanelWindow $script:appPid $true
        $quitButton = if ($null -ne $panelWindow) { Get-PanelButton ([long]$panelWindow.Hwnd) $labels.Quit } else { $null }
        $quitStarted = if ($null -ne $quitButton) { Click-UiaElement $panelWindow.Hwnd $quitButton } else { $false }
    } else {
        $menuHwnd3 = [long]0
        for ($attempt = 0; $attempt -lt 3 -and $menuHwnd3 -eq 0; $attempt++) {
            $icon = Get-TrayIcon
            [TrayNative]::Click($icon.Hwnd, [int](($icon.Left + $icon.Right) / 2), [int](($icon.Top + $icon.Bottom) / 2), $true, 0)
            Start-Sleep -Milliseconds 900
            $menuHwnd3 = [long][TrayNative]::MenuWindow($script:appPid)
        }
        if ($menuHwnd3 -ne 0) {
            $entries3 = [TrayNative]::ReadMenu($menuHwnd3)
            $quitEntry = $entries3 | Where-Object { $_.Depth -eq 0 -and $_.Title.Trim() -eq $labels.Quit -and $_.Enabled -and $_.HasRect } | Select-Object -First 1
            if ($null -ne $quitEntry) {
                Click-NativeTrayMenuEntry $menuHwnd3 $quitEntry
                $quitStarted = $true
            }
        }
    }
    $exited = $process.WaitForExit(12000)
    $quitExitCode = if ($exited) { $process.ExitCode } else { -1 }
    Check "the explicit Quit via $EndWith was applied to a running process" $aliveBeforeQuit
    Check "the explicit Quit via $EndWith ends the app naturally with exit code 0 (no forced termination)" (
        Test-TrayQuitOutcome -AliveBeforeQuit $aliveBeforeQuit -QuitInvoked $quitStarted -Exited $exited -ExitCode $quitExitCode)
    Start-Sleep -Milliseconds 400
    $logFile = Join-Path $configDirectory 'logs/openscl4.log'
    $logLines = if (Test-Path -LiteralPath $logFile) { @(Get-Content -LiteralPath $logFile) } else { @() }
    Step 'application log'
    Add-Log "log file: logs/openscl4.log ($($logLines.Count) lines)"
    foreach ($line in $logLines) { Add-Log "  $line" }
    $events = @(Get-PilotSessionEvents -Lines $logLines)
    Add-Log ('session events: ' + ($events -join ','))
    $expectedEvents = if ($Device -eq 'A3954') { 'opened,closed' } else { 'opened,closed,opened,closed' }
    $alternates = ($events.Count -ge 2) -and ($events.Count % 2 -eq 0)
    for ($eventIndex = 0; $eventIndex -lt $events.Count; $eventIndex++) {
        $expectedWord = if ($eventIndex % 2 -eq 0) { 'opened' } else { 'closed' }
        if ($events[$eventIndex] -ne $expectedWord) { $alternates = $false }
    }
    Check 'the pilot log records one session at a time, each opened session closed before the explicit exit' (($events -join ',') -eq $expectedEvents -and $alternates)
    Check 'the pilot log shows the transport session was closed after the last user action' ($events.Count -ge 2 -and $events[-1] -eq 'closed')
    Check 'the pilot log carries no MAC-like device address' (-not (($logLines -join "`n") -match '(?i)\b([0-9A-F]{2}[:-]){5}[0-9A-F]{2}\b'))
        Check 'the release log records the app version and no error' (($logLines.Count -ge 1) -and (($logLines -join "`n") -match 'OpenSCL4 2\.') -and -not (($logLines -join "`n") -match '(?im)^\S+Z\s+ERROR\b'))
    Add-Log "recovered from clipped first show: $($script:recoveredFromClippedFirstShow)"
} catch {
    Add-Log "SCENARIO ERROR: $($_.Exception.Message)"
    Write-Output "SCENARIO ERROR: $($_.Exception.Message)"
    Check 'the tray acceptance scenario ran to completion' $false
} finally {
    foreach ($own in $script:createdProcesses) {
        if ($null -ne $own -and -not $own.HasExited) {
            try {
                $own.Kill()
                $own.WaitForExit(5000) | Out-Null
                Add-Log "FORCED TERMINATION of harness-owned pid $($own.Id) during cleanup (not an explicit Quit)"
            } catch {}
        }
    }
    try {
        $scrubbed = Protect-TrayText -Text ($log -join "`r`n") -ConfigDirectory $configDirectory -Worktree $repoRoot -OutDir $OutDir -Temp ([System.IO.Path]::GetTempPath()) -UserProfile $env:USERPROFILE -HostName $env:COMPUTERNAME
        Set-Content -Path (Join-Path $OutDir "$stem-uia.txt") -Value $scrubbed -Encoding utf8
        Set-Content -Path (Join-Path $OutDir "$stem-checks.txt") -Value (($checks -join "`r`n")) -Encoding utf8
    } catch { Write-Output "could not write evidence: $($_.Exception.Message)" }
    Remove-Item -Recurse -Force -Path $configDirectory -ErrorAction SilentlyContinue
}
$passed = $checks.Count - $failures.Count
Write-Output "SUMMARY: PASS=$passed FAIL=$($failures.Count) CHECKS=$($checks.Count)"
if ($failures.Count -gt 0) {
    Write-Output ('FAILED: ' + ($failures -join '; '))
    exit 1
}
Write-Output "PASSED: $($checks.Count) checks; evidence in $OutDir"
exit 0
}
finally {
    Exit-WindowsUiaGuard $uiaGuard
}
