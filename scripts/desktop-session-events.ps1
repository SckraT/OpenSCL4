# The tracing target and event field are shared by the window and tray checks.
# Keep every occurrence in log order, including a duplicate opening or a failed recovery.
function Get-DesktopSessionEvents {
    param([string[]]$Lines)
    foreach ($line in $Lines) {
        if ($line -cmatch '(?:^|\s)openscl4_desktop::session:\s+(?:.*\s)?event="(opened|closed|lost|recovered)"\s*$') {
            $Matches[1]
        }
    }
}

# Check the complete history only after Quit. While running, callers compare the observed prefix.
function Test-DesktopSessionSequence {
    param([string[]]$Events, [int]$Sessions, [switch]$Recovery)
    if ($Recovery) {
        return $Sessions -eq 1 -and ($Events -join ',') -ceq 'opened,lost,recovered,closed'
    }
    return $Sessions -gt 0 -and ($Events -join ',') -ceq ((@('opened', 'closed') * $Sessions) -join ',')
}
