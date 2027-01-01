function New-WindowsUiaResultsDirectory([string]$RepoRoot, [string]$OutDir) {
    if (-not $OutDir) {
        $OutDir = Join-Path $RepoRoot ".local/uia/$([guid]::NewGuid().ToString('n'))"
    }
    return (New-Item -ItemType Directory -Force -Path $OutDir).FullName
}

# Claim a new directory before returning its path to cleanup. A caller-supplied parent
# may already contain fault triggers or data from another run.
function New-WindowsUiaTempDirectory([string]$Parent = [System.IO.Path]::GetTempPath()) {
    $path = Join-Path $Parent ("openscl4-test-" + [guid]::NewGuid().ToString('n'))
    return (New-Item -ItemType Directory -Path $path -ErrorAction Stop).FullName
}

function Get-WindowsUiaEnvironment {
    $previous = @{}
    foreach ($name in @(
        'OPENSCL4_CONFIG_DIR', 'SLINT_BACKEND', 'RUST_LOG', 'OPENSCL4_TEST_FAULT_DIR',
        'OPENSCL4_TEST_OPENER', 'OPENSCL4_TEST_DISCOVERY', 'OPENSCL4_TEST_EXPORT_PATH',
        'OPENSCL4_TEST_OPEN_URI_PATH', 'OPENSCL4_TEST_PROFILE_IMPORT_PATH', 'OPENSCL4_TEST_PROFILE_EXPORT_PATH'
    )) {
        $previous[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
    }
    return $previous
}

function Set-WindowsUiaEnvironment([hashtable]$Variables, [switch]$Clear) {
    foreach ($name in $Variables.Keys) {
        # PowerShell can bind $null to the empty string. An empty RUST_LOG overrides
        # the app's INFO filter and hides session events, so request a real null.
        if ($Clear -or $null -eq $Variables[$name]) {
            [Environment]::SetEnvironmentVariable($name, [NullString]::Value, 'Process')
        } else {
            [Environment]::SetEnvironmentVariable($name, $Variables[$name], 'Process')
        }
    }
}

function Enter-WindowsUiaGuard {
    # The named mutex is scoped to the interactive Windows session, across both harnesses and worktrees.
    # Require a newly created mutex because a mutex already owned by this thread would allow a nested entry.
    $created = $false
    $mutex = [System.Threading.Mutex]::new($true, 'Local\OpenSCL4.WindowsUia', [ref]$created)
    if (-not $created) {
        $mutex.Dispose()
        throw 'Another OpenSCL4 UI Automation run is active in this Windows session.'
    }

    $otherApps = @(Get-Process -Name 'openscl4' -ErrorAction SilentlyContinue)
    if ($otherApps.Count -gt 0) {
        Exit-WindowsUiaGuard $mutex
        $processIds = ($otherApps | ForEach-Object Id) -join ', '
        throw "Another openscl4 process is active ($processIds). Close it before running UI Automation."
    }
    return $mutex
}

function Exit-WindowsUiaGuard([System.Threading.Mutex]$mutex) {
    try { $mutex.ReleaseMutex() }
    finally { $mutex.Dispose() }
}

function Set-WindowsUiaForeground([IntPtr]$window, [uint32]$processId) {
    if (-not ('OpenScl4UiaFocus' -as [type])) {
        Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Threading;

public static class OpenScl4UiaFocus {
    [StructLayout(LayoutKind.Sequential)] private struct Message {
        public IntPtr Hwnd;
        public uint Id;
        public UIntPtr WParam;
        public IntPtr LParam;
        public uint Time;
        public int X, Y;
        public uint Private;
    }

    [DllImport("kernel32.dll")] private static extern uint GetCurrentThreadId();
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] private static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] private static extern bool AttachThreadInput(uint thread, uint other, bool attach);
    [DllImport("user32.dll")] private static extern bool BringWindowToTop(IntPtr hwnd);
    [DllImport("user32.dll")] private static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll", EntryPoint = "PeekMessageW")]
    private static extern bool PeekMessage(out Message message, IntPtr hwnd, uint first, uint last, uint remove);

    private static bool WaitForForeground(IntPtr hwnd) {
        for (int attempt = 0; attempt < 10; attempt++) {
            if (GetForegroundWindow() == hwnd) return true;
            Thread.Sleep(25);
        }
        return GetForegroundWindow() == hwnd;
    }

    public static bool Activate(IntPtr hwnd, uint expectedPid) {
        if (hwnd == IntPtr.Zero || expectedPid == 0) return false;
        uint current = GetCurrentThreadId();
        Message ignored;
        PeekMessage(out ignored, IntPtr.Zero, 0, 0, 0); // Ensure the calling thread has an input queue.
        for (int attempt = 0; attempt < 3; attempt++) {
            uint owner;
            uint targetThread = GetWindowThreadProcessId(hwnd, out owner);
            if (targetThread == 0 || owner != expectedPid || !IsWindowVisible(hwnd)) return false;
            IntPtr foreground = GetForegroundWindow();
            if (foreground == hwnd) return true;
            uint foregroundThread = GetWindowThreadProcessId(foreground, out owner);
            bool targetAttached = targetThread != current && AttachThreadInput(current, targetThread, true);
            bool foregroundAttached = foregroundThread != 0 && foregroundThread != current &&
                foregroundThread != targetThread && AttachThreadInput(current, foregroundThread, true);
            try {
                BringWindowToTop(hwnd);
                SetForegroundWindow(hwnd);
                WaitForForeground(hwnd);
            } finally {
                if (foregroundAttached) AttachThreadInput(current, foregroundThread, false);
                if (targetAttached) AttachThreadInput(current, targetThread, false);
            }
            if (WaitForForeground(hwnd)) return true;
        }
        return false;
    }
}
'@
    }
    return [OpenScl4UiaFocus]::Activate($window, $processId)
}
