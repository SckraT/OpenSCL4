# Pure checks for the Windows tray acceptance scenario (#446). Dot-sourced by `tray-panel-check.ps1` and
# exercised by `scripts/tests/test_tray_panel_check.py`; no Win32 call or desktop state lives here, so every
# rule can be tested in isolation.

# Whether a panel window rectangle is inside the monitor's work area, has the expected logical width and does not
# overlap the taskbar. All values are physical pixels, as returned by GetWindowRect and the monitor APIs.
function Test-TrayWindowPlacement {
    param(
        [Parameter(Mandatory = $true)]$PanelRect,
        [Parameter(Mandatory = $true)]$WorkArea,
        [Parameter(Mandatory = $true)]$Taskbar,
        [double]$ExpectedWidth = 470,
        [double]$Tolerance = 2
    )
    $inside = ($PanelRect.Left -ge ($WorkArea.Left - $Tolerance)) -and
        ($PanelRect.Top -ge ($WorkArea.Top - $Tolerance)) -and
        ($PanelRect.Right -le ($WorkArea.Right + $Tolerance)) -and
        ($PanelRect.Bottom -le ($WorkArea.Bottom + $Tolerance))
    $width = $PanelRect.Right - $PanelRect.Left
    $height = $PanelRect.Bottom - $PanelRect.Top
    $widthMatches = [Math]::Abs($width - $ExpectedWidth) -le $Tolerance
    $overlapX = [Math]::Min($PanelRect.Right, $Taskbar.Right) - [Math]::Max($PanelRect.Left, $Taskbar.Left)
    $overlapY = [Math]::Min($PanelRect.Bottom, $Taskbar.Bottom) - [Math]::Max($PanelRect.Top, $Taskbar.Top)
    $overlapsTaskbar = ($overlapX -gt $Tolerance) -and ($overlapY -gt $Tolerance)
    [pscustomobject]@{
        InsideWorkArea = $inside
        Width = $width
        Height = $height
        WidthMatches = $widthMatches
        OverlapsTaskbar = $overlapsTaskbar
        PositiveSized = ($width -gt 0) -and ($height -gt 0)
    }
}

# Whether every content rectangle (e.g. the panel's accessibility root and its actions) lies inside the native
# panel window rectangle. The first show of the Windows backend used to size the window to the pre-layout height,
# leaving the footer outside while the accessibility tree already had the full content extent (#446 defect).
function Test-TrayContentFitsWindow {
    param(
        [Parameter(Mandatory = $true)]$PanelRect,
        [Parameter(Mandatory = $true)][AllowEmptyCollection()][object[]]$ContentRects,
        [double]$Tolerance = 2
    )
    if ($null -eq $ContentRects -or $ContentRects.Count -eq 0) { return $false }
    foreach ($rect in $ContentRects) {
        if ($null -eq $rect) { return $false }
        if ($rect.Left -lt ($PanelRect.Left - $Tolerance) -or
            $rect.Top -lt ($PanelRect.Top - $Tolerance) -or
            $rect.Right -gt ($PanelRect.Right + $Tolerance) -or
            $rect.Bottom -gt ($PanelRect.Bottom + $Tolerance)) {
            return $false
        }
    }
    return $true
}

# Whether two physical-pixel rectangles overlap by more than the tolerance on both axes. Used to tell whether a
# shell tooltip popup covers the panel when its screenshot is taken, and to keep that overlap rule unit-testable.
function Test-TrayRectOverlap {
    param(
        [Parameter(Mandatory = $true)]$First,
        [Parameter(Mandatory = $true)]$Second,
        [double]$Tolerance = 0
    )
    $overlapX = [Math]::Min($First.Right, $Second.Right) - [Math]::Max($First.Left, $Second.Left)
    $overlapY = [Math]::Min($First.Bottom, $Second.Bottom) - [Math]::Max($First.Top, $Second.Top)
    return ($overlapX -gt $Tolerance) -and ($overlapY -gt $Tolerance)
}

# Reads the WS_EX_TOOLWINDOW / WS_EX_APPWINDOW bits: the panel must be a tool window without an app-window bit,
# which keeps it out of the taskbar and Alt+Tab.
function Test-TrayWindowStyle {
    param([Parameter(Mandatory = $true)][long]$ExStyle)
    $toolWindow = ($ExStyle -band 0x80) -ne 0
    $appWindow = ($ExStyle -band 0x40000) -ne 0
    [pscustomobject]@{
        ToolWindow = $toolWindow
        AppWindow = $appWindow
        ToolWithoutApp = $toolWindow -and (-not $appWindow)
    }
}

# Extracts the session lifecycle lines the modular pilot writes to `logs/openscl4.log`.
function Get-PilotSessionEvents {
    param([string[]]$Lines)
    $events = New-Object System.Collections.Generic.List[string]
    foreach ($line in $Lines) {
        if ($line -match 'the pilot session opened') { $events.Add('opened') }
        elseif ($line -match 'the pilot session closed') { $events.Add('closed') }
    }
    return $events.ToArray()
}

# Extracts the legacy release controller's lifecycle lines (target `openscq30_desktop::lifecycle`).
function Get-ReleaseLifecycleEvents {
    param([string[]]$Lines)
    $events = New-Object System.Collections.Generic.List[string]
    foreach ($line in $Lines) {
        if ($line -match 'release session opened') { $events.Add('opened') }
        elseif ($line -match 'release session closed') { $events.Add('closed') }
        elseif ($line -match 'release transport released') { $events.Add('released') }
    }
    return $events.ToArray()
}

# Whether an explicit Quit produced a natural, successful exit. The app must have been alive before the click, the
# Quit control must have been invoked, the process must have exited while the harness waited for it, and its exit code
# must be 0. A forced kill, a still-running process or a non-zero code all fail.
function Test-TrayQuitOutcome {
    param(
        [bool]$AliveBeforeQuit,
        [bool]$QuitInvoked,
        [bool]$Exited,
        [int]$ExitCode
    )
    return $AliveBeforeQuit -and $QuitInvoked -and $Exited -and ($ExitCode -eq 0)
}

# Replaces machine-specific paths, the user's home and host name in evidence text. The committed log must not
# carry personal paths; callers pass the directories they know.
function Protect-TrayText {
    param(
        [AllowEmptyString()][string]$Text,
        [string]$ConfigDirectory = '',
        [string]$Worktree = '',
        [string]$OutDir = '',
        [string]$Temp = '',
        [string]$UserProfile = '',
        [string]$HostName = ''
    )
    if ([string]::IsNullOrEmpty($Text)) { return $Text }
    $result = $Text
    $pairs = @(
        @($ConfigDirectory, '<config>'),
        @($OutDir, '<out>'),
        @($Worktree, '<worktree>'),
        @($Temp, '<temp>')
    )
    foreach ($pair in $pairs) {
        if (-not [string]::IsNullOrEmpty($pair[0])) {
            $result = $result.Replace($pair[0], $pair[1])
        }
    }
    if (-not [string]::IsNullOrEmpty($UserProfile)) {
        $result = $result.Replace($UserProfile, '<home>')
    }
    if (-not [string]::IsNullOrEmpty($HostName)) {
        $result = $result.Replace($HostName, '<host>')
    }
    return $result
}

# Evaluates the native menu read with the documented Win32 menu API (`MN_GETHMENU`, `GetMenuStringW`, `GetSubMenu`,
# `GetMenuState`, `GetMenuItemRect`). Items are objects with Title, Enabled, IsSubmenu, Depth, Index. A leading
# "✓ " on a mode or preset is the check mark Slint draws in the menu title itself and is ignored when matching.
function Test-TrayNativeMenu {
    param(
        [Parameter(Mandatory = $true)][AllowEmptyCollection()][object[]]$Items,
        [Parameter(Mandatory = $true)][string]$DeviceName,
        [Parameter(Mandatory = $true)][string]$ConnectedWord,
        [Parameter(Mandatory = $true)][string]$SoundModeWord,
        [Parameter(Mandatory = $true)][string]$QuickPresetsWord,
        [Parameter(Mandatory = $true)][string]$NoPresetsWord,
        [Parameter(Mandatory = $true)][string]$OpenLabel,
        [Parameter(Mandatory = $true)][string]$QuitLabel,
        [AllowEmptyCollection()][string[]]$ModeLabels = @(),
        [AllowEmptyCollection()][string[]]$AbsentModeLabels = @(),
        [string]$PresetName = ''
    )
    $normalized = @()
    foreach ($item in $Items) {
        if ($null -eq $item) { continue }
        $title = [string]$item.Title
        $clean = ($title -replace '^✓\s*', '').Trim()
        $normalized += [pscustomobject]@{
            Title = $title
            CleanTitle = $clean
            Enabled = [bool]$item.Enabled
            IsSubmenu = [bool]$item.IsSubmenu
            Depth = [int]$item.Depth
            Index = [int]$item.Index
            Separator = [bool]$item.Separator
        }
    }
    $top = @($normalized | Where-Object { $_.Depth -eq 0 -and -not $_.Separator })
    $children = @($normalized | Where-Object { $_.Depth -eq 1 -and -not $_.Separator })
    $allText = ($normalized | ForEach-Object { $_.CleanTitle }) -join "`n"
    $deviceTitle = "$DeviceName · $ConnectedWord"
    $hasDeviceStatus = @($top | Where-Object { $_.CleanTitle -eq $deviceTitle -and -not $_.Enabled }).Count -ge 1
    $hasBatteryLine = @($top | Where-Object { $_.CleanTitle -match '%' -and -not $_.Enabled }).Count -ge 1
    $modesMenu = @($top | Where-Object { $_.CleanTitle -eq $SoundModeWord -and $_.IsSubmenu -and $_.Enabled }).Count -ge 1
    $presetsMenu = @($top | Where-Object { $_.CleanTitle -eq $QuickPresetsWord -and $_.IsSubmenu -and $_.Enabled }).Count -ge 1
    $modeItems = @($children | Where-Object { $null -ne $_.CleanTitle })
    $allModesPresent = $true
    if ($ModeLabels.Count -gt 0) {
        if (-not $modesMenu) { $allModesPresent = $false }
        foreach ($label in $ModeLabels) {
            if (@($normalized | Where-Object { $_.Depth -eq 1 -and $_.CleanTitle -eq $label }).Count -lt 1) {
                $allModesPresent = $false
            }
        }
    } else {
        # A model with no sound modes (A3949) must not advertise a Sound mode submenu or any mode entry.
        $allModesPresent = -not $modesMenu
    }
    $absentModesAbsent = $true
    foreach ($label in $AbsentModeLabels) {
        if ($allText -match [regex]::Escape($label)) { $absentModesAbsent = $false }
    }
    $presetPresent = $true
    if (-not [string]::IsNullOrEmpty($PresetName)) {
        $presetPresent = $presetsMenu -and (@($normalized | Where-Object { $_.Depth -eq 1 -and $_.CleanTitle -eq $PresetName }).Count -ge 1)
    } else {
        $presetPresent = $presetsMenu -and (@($normalized | Where-Object { $_.Depth -eq 1 -and $_.CleanTitle -eq $NoPresetsWord -and -not $_.Enabled }).Count -ge 1)
    }
    $hasOpen = @($top | Where-Object { $_.CleanTitle -eq $OpenLabel -and $_.Enabled -and -not $_.IsSubmenu }).Count -ge 1
    $hasQuit = @($top | Where-Object { $_.CleanTitle -eq $QuitLabel -and $_.Enabled -and -not $_.IsSubmenu }).Count -ge 1
    $hasLdac = $allText -match '(?i)\bLDAC\b'
    [pscustomobject]@{
        ItemCount = $normalized.Count
        TopLevelTitles = @($top | ForEach-Object { $_.CleanTitle })
        ChildTitles = @($children | ForEach-Object { $_.CleanTitle })
        DeviceStatus = $hasDeviceStatus
        BatteryLine = $hasBatteryLine
        ModesMenu = $modesMenu
        ModesPresent = $allModesPresent
        AbsentModesAbsent = $absentModesAbsent
        PresetsMenu = $presetsMenu
        PresetPresent = $presetPresent
        OpenItem = $hasOpen
        QuitItem = $hasQuit
        HasLdac = $hasLdac
    }
}

# Checks the accessible text dumped for the panel. The labels are supplied by the caller in the run's language;
# the checks are structural so the same rules apply to every model.
function Test-TrayPanelTree {
    param(
        [AllowEmptyString()][string]$Tree,
        [Parameter(Mandatory = $true)][string]$RootLabel,
        [Parameter(Mandatory = $true)][string]$DeviceName,
        [Parameter(Mandatory = $true)][string]$ConnectedLabel,
        [AllowEmptyCollection()][string[]]$BatteryLines = @(),
        [AllowEmptyCollection()][string[]]$ModeLabels = @(),
        [string]$SelectedMode = '',
        [string[]]$AbsentModeLabels = @(),
        [AllowEmptyCollection()][string[]]$PresetNames = @(),
        [Parameter(Mandatory = $true)][string]$OpenLabel,
        [Parameter(Mandatory = $true)][string]$QuitLabel,
        [string]$SoundModeLabel = 'Sound mode',
        [string]$QuickPresetsLabel = 'Quick presets'
    )
    $text = if ($null -eq $Tree) { '' } else { ([string]$Tree) -replace "`r`n", "`n" -replace "`r", "`n" }
    $hasRoot = $text -match ("(?m)^Group name='" + [regex]::Escape($RootLabel) + "'")
    $hasDevice = $text -match ("(?m)^Group name='" + [regex]::Escape($DeviceName) + "'") -and
        ($text -match ("Text name='" + [regex]::Escape($DeviceName) + "'")) -and
        ($text -match ("Text name='" + [regex]::Escape($ConnectedLabel) + "'"))
    $batteriesPresent = $true
    foreach ($line in $BatteryLines) {
        if ($text -notmatch ("(?m)^Text name='" + [regex]::Escape($line) + "'")) { $batteriesPresent = $false }
    }
    $modesPresent = $true
    if ($ModeLabels.Count -gt 0) {
        if ($text -notmatch ("(?m)^Group name='" + [regex]::Escape($SoundModeLabel) + "'")) { $modesPresent = $false }
        foreach ($label in $ModeLabels) {
            if ($text -notmatch ("(?m)^Button name='" + [regex]::Escape($label) + "'")) { $modesPresent = $false }
        }
        if (-not [string]::IsNullOrEmpty($SelectedMode)) {
            $selectedPattern = "(?m)^Button name='" + [regex]::Escape($SelectedMode) + "'[^\r\n]*toggle=On$"
            if ($text -notmatch $selectedPattern) { $modesPresent = $false }
            foreach ($label in $ModeLabels) {
                if ($label -eq $SelectedMode) { continue }
                $otherPattern = "(?m)^Button name='" + [regex]::Escape($label) + "'[^\r\n]*toggle=(?!On)"
                if ($text -notmatch $otherPattern) { $modesPresent = $false }
            }
        }
    } else {
        # A model without sound modes (A3949) shows no Sound mode group and no mode tile.
        if ($text -match ("(?m)^Group name='" + [regex]::Escape($SoundModeLabel) + "'")) { $modesPresent = $false }
    }
    $absentModesAbsent = $true
    foreach ($label in $AbsentModeLabels) {
        if ($text -match ("(?m)^Button name='" + [regex]::Escape($label) + "'")) { $absentModesAbsent = $false }
    }
    $presetsPresent = $true
    if ($PresetNames.Count -gt 0) {
        if ($text -notmatch ("(?m)^Group name='" + [regex]::Escape($QuickPresetsLabel) + "'")) { $presetsPresent = $false }
        foreach ($name in $PresetNames) {
            if ($text -notmatch ("(?m)^Button name='" + [regex]::Escape($name) + "'")) { $presetsPresent = $false }
        }
    } else {
        # A model without saved presets must show no Quick presets group and no preset button. Allowed buttons are
        # exactly its mode tiles plus Open and Quit (A3949 has no mode tiles at all).
        if ($text -match ("(?m)^Group name='" + [regex]::Escape($QuickPresetsLabel) + "'")) { $presetsPresent = $false }
        $allowedButtonNames = @($ModeLabels) + @($OpenLabel, $QuitLabel)
        foreach ($buttonMatch in [regex]::Matches($text, "(?m)^Button name='([^']+)'")) {
            if ($allowedButtonNames -notcontains $buttonMatch.Groups[1].Value) { $presetsPresent = $false }
        }
    }
    $hasOpen = $text -match ("(?m)^Button name='" + [regex]::Escape($OpenLabel) + "'")
    $hasQuit = $text -match ("(?m)^Button name='" + [regex]::Escape($QuitLabel) + "'")
    $hasLdac = $text -match '(?i)\bLDAC\b'
    $hasMacOrDrivePath = $text -match '(?i)\b([0-9A-F]{2}[:-]){5}[0-9A-F]{2}\b' -or $text -match '[A-Za-z]:\\'
    [pscustomobject]@{
        HasRoot = $hasRoot
        DeviceAndStatus = $hasDevice
        Batteries = $batteriesPresent
        Modes = $modesPresent
        AbsentModesAbsent = $absentModesAbsent
        Presets = $presetsPresent
        OpenButton = $hasOpen
        QuitButton = $hasQuit
        HasLdac = $hasLdac
        HasMacOrDrivePath = $hasMacOrDrivePath
    }
}
