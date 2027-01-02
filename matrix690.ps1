# Windows native acceptance supplement for #674–677. Dot-source only in a dedicated hosted QA copy of
# scripts/desktop-app-check.ps1 after installing its virtual environment and before its main Start-Process.
# Follow Invoke-Plan690Matrix in the -WindowLayout branch. Keep the parent guard, target validation and cleanup.
if ($env:GITHUB_ACTIONS -ne 'true' -or -not $WindowLayout -or $SettingsOnly -or $FocusOnly -or $TrayOnly -or
    -not $uiaGuard -or $env:OPENSCL4_TEST_OPENER -ne 'virtual' -or
    $env:OPENSCL4_CONFIG_DIR -ne $configDirectory -or [string]::IsNullOrWhiteSpace($configDirectory)) {
    throw '#690 requires a guarded virtual -WindowLayout run on an isolated GitHub-hosted desktop.'
}
if ($env:OPENSCL4_MATRIX690 -cnotmatch '^(light|dark)-(100|110|125)$') { throw 'Invalid #690 combination.' }
$matrixTheme = $Matches[1]
$matrixScale = [int]$Matches[2]
$matrixSource = $env:OPENSCL4_MATRIX690_SHA
$matrixHash = (Get-FileHash -LiteralPath $ExePath -Algorithm SHA256).Hash
if ($matrixSource -cnotmatch '^[0-9a-f]{40}$' -or $matrixHash -ne $env:OPENSCL4_MATRIX690_HASH) {
    throw '#690 requires the exact source SHA and verified executable hash.'
}
$matrixTag = "$Language-$matrixTheme-$matrixScale"
$matrixCsv = Join-Path $OutDir "matrix690-$matrixTag.csv"
if (Test-Path -LiteralPath $matrixCsv) { throw 'Choose a fresh output directory for each combination.' }
$matrixConfig = Join-Path $configDirectory 'openscl4-config.toml'
Add-Content -LiteralPath $matrixConfig -Encoding utf8 -Value @(
    ('theme = "{0}"' -f $matrixTheme), ('contentScale = "{0}"' -f $matrixScale)
)
$env:OPENSCL4_TEST_EXPORT_PATH = $diagnosticExportPath
$env:OPENSCL4_TEST_PROFILE_IMPORT_PATH = $profileImportPath
$env:OPENSCL4_TEST_PROFILE_EXPORT_PATH = $profileExportPath
$env:OPENSCL4_TEST_FAULT_DIR = Join-Path $configDirectory 'fault'
if ($env:OPENSCL4_MATRIX690_FAULT -eq '1') { $env:OPENSCL4_TEST_OPENER = 'virtual-fault' }
Set-Content -LiteralPath $profileImportPath -Encoding utf8 -Value @'
[{"name":"690 test profile","volumeAdjustments":[1.25,0,0,0,0,0,0,0]}]
'@

Add-Type -AssemblyName System.Windows.Forms
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class Plan690Window {
    [StructLayout(LayoutKind.Sequential)] struct R { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] struct P { public int X, Y; }
    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr h, out R rect);
    [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr h, ref P point);
    [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr h);
    public static int[] Bounds(IntPtr window) {
        R rect;
        P p = new P();
        if (!GetClientRect(window, out rect) || !ClientToScreen(window, ref p))
            throw new InvalidOperationException("No usable #690 window.");
        return new int[] { p.X, p.Y, rect.Right - rect.Left, rect.Bottom - rect.Top };
    }
}
'@

function Get-Plan690Bounds {
    Assert-AppWindow $handle $windowProcessId
    [DesktopNative]::RequireForeground($handle, $windowProcessId)
    $v = [Plan690Window]::Bounds($handle)
    $outer = New-Object DesktopNative+Rect
    if (-not [DesktopNative]::GetWindowRect($handle, [ref]$outer)) { throw '#690 cannot read frame bounds.' }
    $dpi = [DesktopNative]::GetDpiForWindow($handle)
    if ($dpi -ne 96) { throw "#690 needs 96 DPI for adjacent logical widths (actual $dpi)." }
    [pscustomobject]@{
        X = $v[0]; Y = $v[1]; Width = $v[2]; Height = $v[3]
        FrameWidth = $outer.Right - $outer.Left; FrameHeight = $outer.Bottom - $outer.Top
        Dpi = $dpi; LogicalWidth = $v[2] * 96 / $dpi; LogicalHeight = $v[3] * 96 / $dpi
    }
}

function Set-Plan690Size([int]$Width, [int]$Height) {
    $old = Get-Plan690Bounds
    $fw = $Width + $old.FrameWidth - $old.Width
    $fh = $Height + $old.FrameHeight - $old.Height
    if ($fw -gt $matrixArea.Width -or $fh -gt $matrixArea.Height) {
        throw "#690 requested client $Width x $Height needs $fw x $fh on the working desktop."
    }
    # Keep Z order and activation, position the outer window entirely inside the working area.
    if (-not [DesktopNative]::SetWindowPos($handle, [IntPtr]::Zero, $matrixArea.Left, $matrixArea.Top, $fw, $fh, 0x0014)) {
        throw '#690 SetWindowPos failed.'
    }
    for ($i = 0; $i -lt 15; $i++) {
        Start-Sleep -Milliseconds 100
        $now = Get-Plan690Bounds
        if ($now.Width -eq $Width -and $now.Height -eq $Height) {
            Start-Sleep -Milliseconds 220
            return
        }
    }
    throw "Requested client $Width x $Height, got $($now.Width) x $($now.Height)."
}

# Read only the test process. Cache properties together to keep each combination bounded on a hosted VM.
function Get-Plan690Elements($Bounds) {
    [DesktopNative]::RequireForeground($handle, $windowProcessId)
    $request = [System.Windows.Automation.CacheRequest]::new()
    $element = [System.Windows.Automation.AutomationElement]
    $selected = [System.Windows.Automation.SelectionItemPattern]::IsSelectedProperty
    $toggle = [System.Windows.Automation.TogglePattern]::ToggleStateProperty
    foreach ($property in @($element::NameProperty, $element::ControlTypeProperty, $element::BoundingRectangleProperty,
            $element::IsOffscreenProperty, $element::IsEnabledProperty, $selected, $toggle)) {
        $request.Add($property)
    }
    $request.Push()
    try {
        $all = $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
    } finally { $request.Pop() }
    foreach ($node in $all) {
        $props = $node.Cached
        $r = $props.BoundingRectangle
        if ($props.IsOffscreen -or -not $props.Name -or $r.IsEmpty -or $r.Width -le 0 -or $r.Height -le 0) { continue }
        $x = $r.Left - $Bounds.X
        $y = $r.Top - $Bounds.Y
        # A clipped ScrollArea can still expose distant rows. Test only items intersecting this viewport.
        if ($y + $r.Height -le 0 -or $y -ge $Bounds.Height) { continue }
        $state = $node.GetCachedPropertyValue($toggle, $true)
        $selection = $node.GetCachedPropertyValue($selected, $true)
        [pscustomobject]@{
            Name = $props.Name; Role = $props.ControlType.ProgrammaticName.Substring(12)
            X = [math]::Round($x, 1); Y = [math]::Round($y, 1)
            W = [math]::Round($r.Width, 1); H = [math]::Round($r.Height, 1)
            Enabled = $props.IsEnabled
            Selected = if ($selection -is [bool]) { [string]$selection } else { '' }
            Toggle = if ($state -is [System.Windows.Automation.ToggleState]) { [string]$state } else { '' }
        }
    }
}

function Get-Plan690Label([string]$En, [string]$Ru) {
    if ($Language -eq 'ru') { return $Ru }
    return $En
}


function Require-Plan690([string]$Name, [bool]$Condition) {
    Check "$matrixTag $Name" $Condition | Out-Host
    if (-not $Condition) {
        $null = Dump-Tree "Matrix #690 failed $Name"
        Save-Screenshot 'failure'
        throw "Matrix #690 stopped at $Name."
    }
}

function Get-Plan690One($Nodes, [string]$Name, [string]$Role = '') {
    $items = @($Nodes | Where-Object { $_.Name -eq $Name -and (!$Role -or $_.Role -eq $Role) })
    Require-Plan690 "one $Role $Name within the window" ($items.Count -eq 1)
    return $items[0]
}

function Open-Plan690Page([string]$Name) {
    $null = Wait-Tree ([regex]::Escape("TabItem name='$Name'")) 20
    Require-Plan690 "focus sidebar $Name" (Focus-Named (Name-Pattern $Name))
    $target = Focused-Element
    Require-Plan690 "focus belongs to $Name tab" ($target -and $target.Current.Name -eq $Name -and
        $target.Current.ControlType -eq [System.Windows.Automation.ControlType]::TabItem)
    Press-Key 0x20
    Start-Sleep -Milliseconds 250
}

function Save-Plan690Frame([string]$Page, [string]$Phase) {
    $b = Get-Plan690Bounds
    $nodes = @(Get-Plan690Elements $b)
    $found = @($nodes | Where-Object { $_.Role -in 'Button','TabItem','CheckBox','Slider','ComboBox','Edit' })
    $outside = @($found | Where-Object { ($_.X -lt -1) -or ($_.X + $_.W -gt $b.Width + 1) })
    Require-Plan690 "$Page $Phase at $($b.Width)x$($b.Height) has no horizontal clipping of named controls" ($found.Count -gt 0 -and $outside.Count -eq 0)
    $focus = Focused-Element
    [pscustomobject]@{
        Source = $matrixSource; SHA256 = $matrixHash; Case = $matrixTag; Page = $Page; Phase = $Phase
        Width = $b.LogicalWidth; Height = $b.LogicalHeight; Dpi = $b.Dpi
        Focus = if ($focus) { $focus.Current.Name } else { '' }
        VisibleNamedControls = $found.Count
    } | Export-Csv -LiteralPath $matrixCsv -Append -NoTypeInformation
    $nodes | Export-Csv -LiteralPath (Join-Path $OutDir "$Page-$Phase-$($b.Width)-uia.csv") -NoTypeInformation
    Save-Screenshot "$Page-$Phase-$($b.Width)"
    return $nodes
}

function Test-Plan690Devices {
    $devices = Get-Plan690Label 'My devices' 'Мои устройства'
    $add = Get-Plan690Label 'Add device' 'Добавить устройство'
    $open = Get-Plan690Label 'Open' 'Открыть'
    $connect = Get-Plan690Label 'Connect' 'Подключить'
    $overview = Get-Plan690Label 'Overview' 'Обзор'
    Open-Plan690Page $devices
    foreach ($size in @(@($wideClient,1062),@(1280,820),@(800,600))) {
        Set-Plan690Size $size[0] $size[1]
        $nodes = @(Save-Plan690Frame 'devices' 'top')
        $null = Get-Plan690One $nodes $add 'Button'
        $card = Get-Plan690One $nodes 'Liberty 4 Pro' 'Group'
        Require-Plan690 "device Add precedes first card at $($size[0])" (($nodes | Where-Object { $_.Name -eq $add -and $_.Role -eq 'Button' } | Select-Object -First 1).Y -lt $card.Y)
    }
    # The last saved card can be reached by tabbing from an adjacent upper action. Drive the real
    # keyboard chain without opening any saved record or injecting transport input.
    Require-Plan690 'focus the unique Add action' (Focus-Named (Name-Pattern $add))
    $lastReached = $false
    for ($i = 0; $i -lt 24; $i++) {
        Press-Tab
        $focused = Focused-Element
        if ($focused -and $focused.Current.Name -eq $connect) {
            $group = [System.Windows.Automation.TreeWalker]::RawViewWalker.GetParent($focused)
            for ($depth = 0; $group -and $depth -lt 8; $depth++) {
                if ($group.Current.Name -eq 'P20i / P25i / R50i · test') { $lastReached = $true; break }
                $group = [System.Windows.Automation.TreeWalker]::RawViewWalker.GetParent($group)
            }
        }
        if ($lastReached) { break }
    }
    Require-Plan690 'Tab reaches the final saved card at 800x600' $lastReached
    $null = Save-Plan690Frame 'devices' 'last-card'
    if ($Language -eq 'ru' -and $matrixScale -eq 125 -and $matrixTheme -eq 'dark') {
        $forgetDevice = Get-Plan690Label 'Forget device' 'Забыть устройство'
        $forget = Get-Plan690Label 'Forget' 'Забыть'
        # Forget only synthetic records created in this process's temporary catalog.
        foreach ($code in @('A3949','A3062','A3954')) {
            Set-Plan690Size $wideClient 1062
            $forgetButton = Find-Card-Action $code $forgetDevice
            if (-not $forgetButton) {
                for ($i = 0; $i -lt 12 -and -not $forgetButton; $i++) {
                    Scroll-Window 1
                    $forgetButton = Find-Card-Action $code $forgetDevice
                }
            }
            Require-Plan690 "synthetic catalog has Forget for $code" ($null -ne $forgetButton)
            Assert-AppWindow $handle $windowProcessId
            Ensure-Foreground
            $pattern = $null
            Require-Plan690 "Forget for $code exposes the native Invoke action" (
                $forgetButton.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern, [ref]$pattern))
            $pattern.Invoke()
            $null = Wait-Tree ([regex]::Escape("Button name='$forget'")) 15
            Require-Plan690 "confirm Forget for $code by keyboard" (Focus-Named (Name-Pattern $forget))
            Press-Key 0x0D
            $closed = Wait-Tree-Confirmed -Condition { param($tree) $tree -notmatch [regex]::Escape("Button name='$forget'") } -TimeoutSeconds 10
            Require-Plan690 "Forget for $code closes the confirmation" $closed.Confirmed
            $successor = Focused-Element
            Require-Plan690 "Forget for $code restores focus to Add or a device action" (
                $successor -and $successor.Current.Name -in @($add,$open,$connect,$forgetDevice) -and -not $successor.Current.IsOffscreen)
            $null = Save-Plan690Frame 'devices' "forgot-$code"
        }
        foreach ($size in @(@($wideClient,1062),@(800,600))) {
            Set-Plan690Size $size[0] $size[1]
            Scroll-Top
            $nodes = @(Save-Plan690Frame 'devices' 'single-card')
            $null = Get-Plan690One $nodes $add 'Button'
            $null = Get-Plan690One $nodes 'Liberty 4 Pro' 'Group'
            Require-Plan690 "no synthetic saved cards after Forget at $($size[0])" (
                @($nodes | Where-Object { $_.Role -eq 'Group' -and $_.Name -match ' · test$' }).Count -eq 0)
        }
    }
    Scroll-Top
    Require-Plan690 'connected virtual card opens Overview' (Invoke-Named (Name-Pattern $open))
    $null = Wait-Tree 'Liberty 4 Pro' 12
    Require-Plan690 'window title reports Overview' ($window.Current.Name.StartsWith("$overview · "))
}

function Test-Plan690Equalizer {
    $eq = Get-Plan690Label 'Equalizer' 'Эквалайзер'
    $bands = Get-Plan690Label 'Equalizer bands: 8' 'Полосы эквалайзера: 8'
    $profiles = Get-Plan690Label 'My profiles' 'Мои профили'
    $warning = Get-Plan690Label 'Changing the equalizer turns off spatial audio.' 'Изменение эквалайзера отключает пространственный звук.'
    $emptyProfiles = Get-Plan690Label 'Save the current sound to come back to it later.' 'Сохраните текущий звук, чтобы вернуться к нему позже.'
    $emptyExport = Get-Plan690Label 'Save a profile to export it.' 'Сохраните профиль, чтобы его экспортировать.'
    $done = Get-Plan690Label 'Done' 'Готово'
    $importOne = Get-Plan690Label 'Import 1 profile' 'Импортировать 1 профиль'
    $words = New-Library-Words
    Open-Plan690Page $eq
    $null = Wait-Tree ([regex]::Escape($bands)) 20
    foreach ($size in @(@($wideClient,1062),@(1512,980),@(1280,820),@(1097,820),@(800,600))) {
        Set-Plan690Size $size[0] $size[1]
        $nodes = @(Save-Plan690Frame 'equalizer' 'top')
        if ($size[0] -ge 1512) {
            $p = Get-Plan690One $nodes $profiles 'Text'
            $t = Get-Plan690One $nodes $words.importExport 'Text'
            $b = Get-Plan690One $nodes $bands 'Text'
            $null = Get-Plan690One $nodes $emptyProfiles 'Text'
            Require-Plan690 "profiles and transfer stack to the right of EQ at $($size[0])" ($p.X -gt $b.X -and [math]::Abs($t.X - $p.X) -le 3 -and $t.Y -gt $p.Y)
        }
        if ($size[0] -le 1097) {
            $null = Get-Plan690One $nodes $profiles 'Button'
            $null = Get-Plan690One $nodes $words.importExport 'Button'
            Require-Plan690 "compact EQ has no duplicate file action at $($size[0])" (-not @($nodes | Where-Object { $_.Name -eq $words.openFile -and $_.Role -eq 'Button' }).Count)
        }
    }

    $warningTree = Scroll-Until-Tree ([regex]::Escape($warning)) 15
    Require-Plan690 'spatial audio warning is reachable outside the dialogs' ($warningTree -match [regex]::Escape($warning))
    Scroll-Top
    Require-Plan690 'open the compact profiles dialog' (Invoke-Named (Name-Pattern $profiles))
    $treeBefore = Wait-Tree ([regex]::Escape($emptyProfiles)) 10
    Require-Plan690 'empty profile dialog explains its first action' ($treeBefore -match [regex]::Escape($emptyProfiles))
    Require-Plan690 'close the empty profiles dialog by keyboard' (Focus-Named (Name-Pattern $done))
    Press-Key 0x0D
    Require-Plan690 'focus returns to the compact profiles action' ((Focused-Element).Current.Name -eq $profiles)
    Require-Plan690 'open the compact exchange dialog' (Invoke-Named (Name-Pattern $words.importExport))
    $emptyTree = Wait-Tree ([regex]::Escape($emptyExport)) 10
    Require-Plan690 'empty export has an explanation and no save action' ($emptyTree -match [regex]::Escape($emptyExport) -and $emptyTree -notmatch [regex]::Escape("Button name='$($words.saveToFile)'"))
    Require-Plan690 'open a virtual import preview' (Invoke-Named (Name-Pattern $words.openFile))
    $null = Wait-Tree ([regex]::Escape($words.importTitle)) 15
    $cancel = Get-Plan690Label 'Cancel' 'Отменить'
    Require-Plan690 'focus Cancel in the import preview' (Focus-Named (Name-Pattern $cancel))
    Set-Plan690Size $wideClient 1062
    $null = Save-Plan690Frame 'equalizer' 'import-preview'
    Require-Plan690 'import preview keeps its focused Cancel when widened' ((Focused-Element).Current.Name -eq $cancel)
    Set-Plan690Size 800 600
    Require-Plan690 'import preview keeps its focused Cancel when narrowed' ((Focused-Element).Current.Name -eq $cancel)
    Press-Key 0x1B
    $cancelled = Wait-Tree ([regex]::Escape($words.openFile)) 10
    Require-Plan690 'Escape returns from the preview without importing' ($cancelled -match [regex]::Escape($emptyExport))
    Require-Plan690 'open the same import preview a second time' (Invoke-Named (Name-Pattern $words.openFile))
    $null = Wait-Tree ([regex]::Escape($importOne)) 10
    Require-Plan690 'confirm import explicitly' (Invoke-Named (Name-Pattern $importOne))
    $null = Wait-Tree ([regex]::Escape($words.saveToFile)) 15
    $saveButton = Find-Control $words.saveToFile ([System.Windows.Automation.ControlType]::Button)
    Require-Plan690 'export is disabled until a profile is selected' ($saveButton -and -not $saveButton.Current.IsEnabled)
    $selectAll = Get-Plan690Label 'Select all' 'Выбрать все'
    Require-Plan690 'select profiles for export' (Toggle-Named (Name-Pattern $selectAll))
    $saveButton = Find-Control $words.saveToFile ([System.Windows.Automation.ControlType]::Button)
    Require-Plan690 'export is enabled when profiles are selected' ($saveButton -and $saveButton.Current.IsEnabled)

    if ($env:OPENSCL4_MATRIX690_FAULT -eq '1') {
        $null = New-Item -ItemType Directory -Force -Path $env:OPENSCL4_TEST_FAULT_DIR
        $null = New-Item -ItemType File -Path (Join-Path $env:OPENSCL4_TEST_FAULT_DIR 'drop')
        $lost = Get-Plan690Label 'Reconnecting to Liberty 4 Pro' 'Переподключение к Liberty 4 Pro'
        $lostTree = Wait-Tree ([regex]::Escape($lost)) 20
        Require-Plan690 'link loss dismisses the modal and removes its file action' ($lostTree -match [regex]::Escape($lost) -and $lostTree -notmatch [regex]::Escape("Button name='$($words.openFile)'"))
        Press-Tab
        $afterDrop = Focused-Element
        Require-Plan690 'keyboard does not focus a hidden profile dialog control' ($afterDrop -and -not $afterDrop.Current.IsOffscreen -and $afterDrop.Current.Name -notin @($done,$words.openFile,$words.saveToFile))
        $null = New-Item -ItemType File -Path (Join-Path $env:OPENSCL4_TEST_FAULT_DIR 'recover')
        $null = Wait-Tree ([regex]::Escape($bands)) 35
        Require-Plan690 'EQ recovers without reopening the modal' ($window.Current.Name.StartsWith("$eq · ") -and (Read-Tree) -notmatch [regex]::Escape("Button name='$($words.openFile)'"))
        Require-Plan690 'exchange can be opened anew after recovery' (Invoke-Named (Name-Pattern $words.importExport))
        $null = Wait-Tree ([regex]::Escape($words.openFile)) 10
    }
    Press-Key 0x1B
}


function Get-Plan690EditValue($Element) {
    $pattern = $null
    if ($Element -and $Element.TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern, [ref]$pattern)) {
        return $pattern.Current.Value
    }
}
function Test-Plan690Diagnostics {
    $diag = Get-Plan690Label 'Diagnostics' 'Диагностика'
    $start = Get-Plan690Label 'Start capture' 'Начать запись'
    $copy = Get-Plan690Label 'Copy logs' 'Скопировать логи'
    $probes = Get-Plan690Label 'Probes' 'Пробы'
    $state = Get-Plan690Label 'State' 'Состояние'
    $battery = Get-Plan690Label 'Battery' 'Заряд'
    $charging = Get-Plan690Label 'Charging' 'Зарядка'
    $success = Get-Plan690Label 'Succeeded' 'Успешно'
    $failedStatus = Get-Plan690Label 'Failed' 'Ошибка'
    $unanswered = Get-Plan690Label 'No answer' 'Нет ответа'
    $note = Get-Plan690Label 'Note (optional)' 'Заметка (необязательно)'
    $saveZip = Get-Plan690Label 'Save ZIP' 'Сохранить ZIP'
    Set-Plan690Size $wideClient 1062
    Open-Plan690Page $diag
    $null = Wait-Tree ([regex]::Escape($copy)) 15
    $sentinel = 'OpenSCL4 native QA ' + [guid]::NewGuid().ToString()
    Set-Clipboard -Value $sentinel
    Require-Plan690 'invoke Copy logs' (Invoke-Named (Name-Pattern $copy))
    $copiedText = Get-Clipboard -Raw
    Require-Plan690 'Copy logs puts current app log text on the disposable clipboard' ($copiedText -and $copiedText -ne $sentinel -and $copiedText -match '^OpenSCL4 \S+ \(windows, \S+\)\r?\n\S')
    Set-Clipboard -Value $sentinel
    $null = Scroll-Until-Tree ([regex]::Escape("Button name='$start'")) 15
    Require-Plan690 'the virtual probe run starts' (Invoke-Named (Name-Pattern $start))
    $null = Scroll-Until-Tree ([regex]::Escape($probes)) 35
    Scroll-Top
    foreach ($size in @(@($wideClient,1062),@(1280,820),@(800,600))) {
        Set-Plan690Size $size[0] $size[1]
        $nodes = @(Save-Plan690Frame 'diagnostics' 'probes')
        $title = Get-Plan690One $nodes $probes 'Text'
        $labels = @(@($state, $battery, $charging) | ForEach-Object { Get-Plan690One $nodes $_ 'Text' })
        $icons = @($nodes | Where-Object { $_.Role -eq 'Text' -and $_.Name -in @($success,$failedStatus) } | Sort-Object Y)
        $results = @($nodes | Where-Object { $_.Role -eq 'Text' -and $_.Name -eq $unanswered } | Sort-Object Y)
        Require-Plan690 "probe names align left at $($size[0])" (@($labels | Where-Object { [math]::Abs($_.X - $title.X) -gt 2 }).Count -eq 0)
        Require-Plan690 "probe rows keep catalog order at $($size[0])" ($labels[0].Y -lt $labels[1].Y -and $labels[1].Y -lt $labels[2].Y)
        Require-Plan690 "one accessible success and two failure icons at $($size[0])" ($icons.Count -eq 3 -and $icons[0].Name -eq $success -and $icons[1].Name -eq $failedStatus -and $icons[2].Name -eq $failedStatus)
        Require-Plan690 "icons align to the left of the labels at $($size[0])" ($icons[0].X -lt $title.X -and @($icons | Where-Object { [math]::Abs($_.X - $icons[0].X) -gt 2 }).Count -eq 0)
        Require-Plan690 "unanswered rows share a status column at $($size[0])" ($results.Count -eq 2 -and $results[0].X -gt $title.X -and
            [math]::Abs($results[1].X - $results[0].X) -le 2 -and $results[0].Y + $results[0].H -le $results[1].Y)
    }

    $null = Scroll-Until-Tree ([regex]::Escape($note)) 20
    Require-Plan690 'focus the diagnostics note' (Focus-Named (Name-Pattern $note))
    $noteText = 'OpenSCL4 QA resize note'
    Require-Plan690 'enter a diagnostics note through the native value pattern' (Set-Edit-Named-Text (Name-Pattern $note) $noteText)
    foreach ($size in @(@($wideClient,1062),@(800,600))) {
        Set-Plan690Size $size[0] $size[1]
        $focus = Focused-Element
        Require-Plan690 "note remains focused and unchanged at $($size[0])" ($focus -and $focus.Current.Name -eq $note -and (Get-Plan690EditValue $focus) -eq $noteText)
    }
    $null = Scroll-Until-Tree ([regex]::Escape($saveZip)) 20
    Require-Plan690 'export the review archive after resizing' (Invoke-Named (Name-Pattern $saveZip))
    for ($i = 0; $i -lt 40 -and !(Test-Path -LiteralPath $diagnosticExportPath); $i++) { Start-Sleep -Milliseconds 250 }
    Require-Plan690 'the diagnostics archive was written' (Test-Path -LiteralPath $diagnosticExportPath)
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zip = [IO.Compression.ZipFile]::OpenRead($diagnosticExportPath)
    try {
        $reader = [IO.StreamReader]::new($zip.GetEntry('manifest.json').Open())
        try { $manifest = $reader.ReadToEnd() | ConvertFrom-Json } finally { $reader.Dispose() }
        Require-Plan690 'exported manifest retains the typed virtual result and the exact note' (
            $manifest.model -eq 'A3954' -and $manifest.note -eq $noteText -and
            ($manifest.probes.status -join ',') -eq 'ok,timeout,timeout' -and
            $manifest.redaction.addresses -and $manifest.redaction.serials)
    } finally { $zip.Dispose() }
}

function Test-Plan690Settings {
    $settings = Get-Plan690Label 'Settings' 'Настройки'
    $appearance = Get-Plan690Label 'Appearance' 'Внешний вид'
    $shortcut = Get-Plan690Label 'Edit home screen' 'Изменить главный экран'
    $diagShortcut = Get-Plan690Label 'Open diagnostics' 'Открыть диагностику'
    $desktop = Get-Plan690Label 'Desktop and quick access' 'Рабочий стол и быстрый доступ'
    $themeLabel = if ($matrixTheme -eq 'dark') { Get-Plan690Label 'Dark' 'Тёмная' } else { Get-Plan690Label 'Light' 'Светлая' }
    $quit = Get-Plan690Label 'Quit OpenSCL4' 'Выйти из OpenSCL4'
    $about = Get-Plan690Label 'About' 'О приложении'
    $diag = Get-Plan690Label 'Diagnostics' 'Диагностика'
    Set-Plan690Size $wideClient 1062
    Open-Plan690Page $settings
    $null = Wait-Tree ([regex]::Escape($appearance)) 15
    foreach ($size in @(@($wideClient,1062),@(1280,820),@(1097,820),@(800,600))) {
        Set-Plan690Size $size[0] $size[1]
        $nodes = @(Save-Plan690Frame 'settings' 'top')
        $a = Get-Plan690One $nodes $appearance 'Text'
        Require-Plan690 "the configured theme and scale are selected at $($size[0])" (
            (Toggle-State (Name-Pattern $themeLabel)) -eq 'On' -and (Toggle-State "^$matrixScale%$") -eq 'On')
        if ($size[0] -eq $wideClient) {
            $s = Get-Plan690One $nodes $shortcut 'Button'
            $d = Get-Plan690One $nodes $diagShortcut 'Button'
            $c = Get-Plan690One $nodes $desktop 'Text'
            Require-Plan690 'wide Settings places both shortcuts before the desktop choices to the right of Appearance' ($c.X -gt $a.X -and $s.Y -lt $d.Y -and $d.Y -lt $c.Y)
        }
    }

    $ordered = Read-FullPageTree -TopPattern ([regex]::Escape($appearance)) -BottomPattern ([regex]::Escape($quit))
    Require-Plan690 'Settings scrolls to Quit at 800x600' $ordered.Complete
    $versionLine = Select-String -Path (Join-Path $repoRoot 'Cargo.toml') -Pattern '^version = "([^"]+)"$' | Select-Object -First 1
    $version = $versionLine.Matches[0].Groups[1].Value
    $credits = Scroll-Until-Tree ([regex]::Escape("OpenSCL4 $version")) 20
    Require-Plan690 'credits use the build version and retain attribution' (
        $credits -match [regex]::Escape("OpenSCL4 $version") -and $credits -match 'GNU GPL 3' -and
        $credits -match 'Kyle Scheuing' -and $credits -match 'OpenSCQ30')
    $null = Get-Plan690One @(Get-Plan690Elements (Get-Plan690Bounds)) $about 'Group'
    $null = Save-Plan690Frame 'settings' 'credits'
    $null = Scroll-Tree ([regex]::Escape("Button name='$diagShortcut'"))
    Require-Plan690 'the shortcut opens Diagnostics' (Invoke-Named (Name-Pattern $diagShortcut))
    $null = Wait-Tree ([regex]::Escape((Get-Plan690Label 'Copy logs' 'Скопировать логи'))) 15
    Require-Plan690 'shortcut Diagnostics uses the same window and title' ($window.Current.Name -eq "$diag — OpenSCL4")

    Set-Plan690Size $wideClient 1062
    Open-Plan690Page $settings
    $newScale = if ($matrixScale -eq 125) { 100 } else { 125 }
    Require-Plan690 "focus scale $newScale%" (Focus-Named "^$newScale%$")
    Press-Key 0x20
    Require-Plan690 'changing scale through Settings retains focus and saves preference' (
        (Wait-Config ('contentScale = "{0}"' -f $newScale)) -and
        (Toggle-State "^$newScale%$") -eq 'On' -and (Focused-Element).Current.Name -eq "$newScale%")
}

function Invoke-Plan690Matrix {
    Ensure-Foreground
    $screen = [System.Windows.Forms.Screen]::FromHandle($handle)
    $matrixArea = $screen.WorkingArea
    $b = Get-Plan690Bounds
    $os = [Environment]::OSVersion.VersionString
    "source=$matrixSource sha256=$matrixHash platform=$os language=$Language theme=$matrixTheme contentScale=$matrixScale dpi=$($b.Dpi) workArea=$($matrixArea.Width)x$($matrixArea.Height) responder=$env:OPENSCL4_TEST_OPENER" |
        Tee-Object -FilePath (Join-Path $OutDir 'environment.txt') | ForEach-Object { $log.Add($_) }
    $wideClient = if ($matrixArea.Width -ge 1640 + $b.FrameWidth - $b.Width) { 1640 } else { 1550 }
    if ($matrixArea.Width -lt $wideClient + $b.FrameWidth - $b.Width -or
        $matrixArea.Height -lt 1062 + $b.FrameHeight - $b.Height) { throw 'The Windows working area cannot fit the widest frame.' }
    Set-Plan690Size $wideClient 1062
    $null = Wait-Tree ([regex]::Escape('Liberty 4 Pro')) 25
    Test-Plan690Devices
    Test-Plan690Equalizer
    Test-Plan690Diagnostics
    Test-Plan690Settings
    Require-Plan690 'all four pages completed the native matrix' ((@(Import-Csv $matrixCsv | Group-Object Page)).Count -eq 4)
    Require-Plan690 'the executable hash stayed constant' ((Get-FileHash -LiteralPath $ExePath -Algorithm SHA256).Hash -eq $matrixHash)
}
