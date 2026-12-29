# Confirmed deletion postconditions for the UI Automation scenario (#312).
#
# `Wait-Tree-Condition` deliberately returns its last tree so its existing callers can keep their behaviour. A
# deletion check cannot use that return value as a success signal: on a timeout it returns the tree that failed the
# condition, which is indistinguishable from the tree that satisfied it. These helpers report confirmation explicitly
# and inspect the whole page, because the accessibility tree only contains what the current viewport exposes.

# Waits for a condition over the window's accessibility tree and returns `{ Confirmed, Tree, Error }`. A timeout, an
# empty tree, an unreadable tree or a throwing condition is never a confirmation. Callers assert `.Confirmed` (and use
# `.Error` in the diagnostic) instead of discarding the wait's result.
function Wait-Tree-Confirmed {
    param(
        [Parameter(Mandatory = $true)][scriptblock]$Condition,
        [int]$TimeoutSeconds = 20,
        [scriptblock]$ReadTree = { Read-Tree },
        [int]$PollMilliseconds = 300
    )
    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    $tree = ''
    $errorText = ''
    while ($true) {
        try {
            $tree = [string](& $ReadTree)
            $errorText = ''
        } catch {
            $tree = ''
            $errorText = $_.Exception.Message
        }
        if (-not [string]::IsNullOrWhiteSpace($tree)) {
            try {
                if (& $Condition $tree) {
                    return [pscustomobject]@{ Confirmed = $true; Tree = $tree; Error = '' }
                }
            } catch {
                $errorText = $_.Exception.Message
            }
        } elseif ([string]::IsNullOrEmpty($errorText)) {
            $errorText = 'the accessibility tree is empty'
        }
        if ((Get-Date) -ge $deadline) { break }
        if ($PollMilliseconds -gt 0) { Start-Sleep -Milliseconds $PollMilliseconds }
    }
    return [pscustomobject]@{ Confirmed = $false; Tree = $tree; Error = $errorText }
}

# Scrolls the page from the top to the bottom and keeps every accessibility-tree observation. The tree only contains
# the part of the page inside the viewport, so a single read cannot prove that a record is absent: a record below the
# fold is missing from the top tree while it still exists. `Complete` is true only after the expected top was seen,
# every read was non-empty, the tree stayed unchanged for `StableReads` reads and an explicit `-BottomPattern` (a
# footer/end-state marker that is only visible at the real bottom, or anywhere on a short page that fits the viewport)
# is in the tree. The marker is what tells a legitimate short page from a scroll that did not move: five identical
# trees alone are not evidence that the bottom was reached. `Tree` is the concatenation of every observation, so a
# pattern match proves the element was reachable at some scroll position and a missing pattern proves it was
# reachable nowhere on the scanned page.
function Read-FullPageTree {
    param(
        [scriptblock]$ReadTree = { Read-Tree },
        [scriptblock]$ScrollTop = { Scroll-Top },
        [scriptblock]$ScrollDown = { Scroll-Window 1 },
        [string]$TopPattern = '',
        [string]$BottomPattern = '',
        [int]$MaxNotches = 60,
        [int]$StableReads = 5,
        [int]$TopAttempts = 3
    )
    $observations = New-Object System.Collections.Generic.List[string]
    $steps = 0
    $stalledWithoutBottom = $false
    try {
        $atTop = $false
        for ($attempt = 0; $attempt -lt $TopAttempts; $attempt++) {
            & $ScrollTop
            $first = [string](& $ReadTree)
            $steps++
            if ([string]::IsNullOrWhiteSpace($first)) {
                return [pscustomobject]@{ Complete = $false; Tree = ''; Steps = $steps; Error = 'the accessibility tree is empty at the top of the page' }
            }
            $observations.Add($first)
            if ([string]::IsNullOrEmpty($TopPattern) -or ($first -match $TopPattern)) { $atTop = $true; break }
            $observations = New-Object System.Collections.Generic.List[string]
        }
        if (-not $atTop) {
            return [pscustomobject]@{ Complete = $false; Tree = ''; Steps = $steps; Error = 'the page did not reach its expected top' }
        }
        $previous = $observations[$observations.Count - 1]
        $unchanged = 0
        for ($notch = 0; $notch -lt $MaxNotches; $notch++) {
            & $ScrollDown
            $tree = [string](& $ReadTree)
            $steps++
            if ([string]::IsNullOrWhiteSpace($tree)) {
                return [pscustomobject]@{ Complete = $false; Tree = ''; Steps = $steps; Error = "the accessibility tree is empty at scroll step $steps" }
            }
            $observations.Add($tree)
            if ($tree -eq $previous) { $unchanged++ } else { $unchanged = 0 }
            $previous = $tree
            if ($unchanged -ge $StableReads) {
                if (-not [string]::IsNullOrEmpty($BottomPattern) -and ($tree -match $BottomPattern)) {
                    return [pscustomobject]@{
                        Complete = $true
                        Tree = ($observations -join "`n---`n")
                        Steps = $steps
                        Error = ''
                    }
                }
                $stalledWithoutBottom = $true
            }
        }
        $errorText = if ([string]::IsNullOrEmpty($BottomPattern)) {
            'no bottom pattern was supplied; the bottom of the page cannot be confirmed'
        } elseif ($stalledWithoutBottom) {
            'the tree stopped changing without the required bottom pattern; scrolling may not have moved the page'
        } else {
            'the scan reached its notch limit before the required bottom pattern'
        }
        return [pscustomobject]@{
            Complete = $false
            Tree = ($observations -join "`n---`n")
            Steps = $steps
            Error = $errorText
        }
    } catch {
        return [pscustomobject]@{
            Complete = $false
            Tree = ($observations -join "`n---`n")
            Steps = $steps
            Error = $_.Exception.Message
        }
    }
}

# Tests a whole-page postcondition for a confirmed deletion. The supplied regexes come from the scenario's localized
# labels. `Passed` requires a non-empty tree, no dialog title, every required page/panel/empty-state pattern and none
# of the patterns that identify the deleted record. `Missing`, `Remaining` and `DialogOpen` explain a failure.
function Test-DeletionPostcondition {
    param(
        [AllowNull()][AllowEmptyString()][string]$Tree,
        [string]$DialogPattern = '',
        [string[]]$RequiredPatterns = @(),
        [string[]]$AbsentPatterns = @()
    )
    $text = if ($null -eq $Tree) { '' } else { [string]$Tree }
    $hasTree = -not [string]::IsNullOrWhiteSpace($text)
    $dialogOpen = $hasTree -and (-not [string]::IsNullOrEmpty($DialogPattern)) -and ($text -match $DialogPattern)
    $missing = @($RequiredPatterns | Where-Object { -not [string]::IsNullOrEmpty($_) -and -not ($text -match $_) })
    $remaining = @($AbsentPatterns | Where-Object { -not [string]::IsNullOrEmpty($_) -and ($text -match $_) })
    [pscustomobject]@{
        Passed = $hasTree -and (-not $dialogOpen) -and ($missing.Count -eq 0) -and ($remaining.Count -eq 0)
        HasTree = $hasTree
        DialogOpen = $dialogOpen
        Missing = $missing
        Remaining = $remaining
    }
}
