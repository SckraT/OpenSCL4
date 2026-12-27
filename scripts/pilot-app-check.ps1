param(
    [string]$ExePath = '',
    [ValidateSet('en', 'ru')][string]$Language = 'en',
    [string]$OutDir = '',
    # Names the committed evidence set: the screenshots become <EvidenceSet>-<name>-<language>.png and the logs
    # <EvidenceSet>-app-check-<language>-{checks,uia}.txt, so a committed set's file names match the names its own log
    # lines report. Omitted, the files keep the language-first names the integration-1.3, #272 and #299 sets committed.
    [string]$EvidenceSet = '',
    # Runs the release window's keyboard-chain scenario (#346) instead of the pilot scenario: the default start
    # (`openscl4.exe` with no arguments, the release path) navigates to Settings on a virtual Liberty 4 Pro, and the
    # scenario checks that Tab reaches and Space acts on the shared Toggle, CheckRow, Segmented and Swatch controls,
    # that their accessibility state is published, and that a device page's shared Toggle joins the same chain. It
    # writes the same checks/UIA/screenshot evidence as the pilot scenario, under the release-window names: the
    # screenshots are already named `release-*`, and `-EvidenceSet` puts `-release` in the log names so both runs of
    # one set can share an output directory (<EvidenceSet>-release-app-check-<language>-{checks,uia}.txt).
    [switch]$ReleaseWindow,
    # Run the no-argument Settings keyboard chain and sidebar only. Skip the multi-window layout matrix.
    [switch]$ReleaseSettingsOnly,
    # Drives only the pilot window's Settings page (#354): the other entry path into the same window renders the same
    # shared Settings page through the modular backend (#358), so the segmented focus rings, their Space/Enter
    # activation and their geometry are checked on it as well. Evidence keeps the pilot naming: `<set>-app-check-
    # <language>-{checks,uia}.txt` with `<set>-<screenshot>-<language>.png`, so a set such as `354-pilot` holds it
    # beside the release-window set of the same ticket.
    [switch]$PilotSettings
)

# Drives the closed pilot's existing OpenSCL4 window (`AppWindow` from desktop/ui/app.slint) through the modular
# session with one owner: the saved-record catalog (the virtual Liberty 4 Pro and, through the debug-only test opener,
# a saved record of each model the scenario opens), the device cards and their Connect action, the Add/Forget actions
# of the app's catalog, the overview, the sound-mode scale and equalizer, the saved equalizer profiles with their
# import and export panels, and a quick preset created and applied on the existing Quick presets page - all in the
# existing window, and the process exits with its session released.
#
# The saved-record path needs no Bluetooth: `OPENSCL4_PILOT_TEST_OPENER=virtual` makes the debug backend write its three saved
# records into the app's saved-device store and answer every entry with the virtual responder of the entry's own model (the
# saved Liberty 4 Pro record answers as the Liberty 4 Pro). A release build ignores it. The Add dialog's platform discovery is
# substituted the same way by `OPENSCL4_PILOT_TEST_DISCOVERY` (one synthetic paired device for the chosen model),
# so the existing dialog writes a real record through the release client's catalog path without Bluetooth; a value
# that names a model code (here `A3005`) makes that model's discovery answer the typed not-found failure, so the
# dialog's translated failure message is driven too (#319).
#
# Procedure:
#   1. start `openscl4 --desktop-pilot` with an isolated configuration, the requested language and the test opener;
#   2. check the My devices page: the live virtual Liberty 4 Pro card (Open, confirmed firmware), the saved record
#      card that offers Connect, the Add device actions, the Forget action of the saved card (the virtual demo entry
#      is not a saved record and offers none), and no Cancel while nothing is being opened;
#   3. focus the saved card's Connect with UI Automation and press Enter: the saved record opens through the test
#      opener in the same window and one process, its card becomes the live one with the confirmed firmware, and the
#      virtual card offers Connect again; take the screenshot;
#   4. focus the card's Open button and press Enter: the Overview page of the same window opens;
#   5. check the Overview: confirmed model/name/firmware/batteries, the existing 1-11 sound-mode scale with the
#      confirmed position and the window's own mode labels and mode text, the wired Edit device screen action and
#      the Customize shortcuts of the pages this backend fills, and no Connect/Cancel action on the device page;
#   6. focus the scale slider, press Left five times with the keyboard: after the session confirms it, the scale
#      reports 6 (Normal) and the Overview names that mode - a request alone never changes it; press Right five
#      times: the scale returns to 11 and names the noise-canceling strength;
#   7. focus the sidebar's Equalizer entry and press Space: the existing Equalizer page opens in the same window;
#   7a. read the sidebar's SOUND and DEVICE order and compare it with the release window's canon (#358): SOUND holds
#      Sound mode, Equalizer, Sound and effects and Quick presets, and DEVICE holds Controls, Comfort, Power and
#      prompts, Connections, Case and About the device; then open Quick presets from the sidebar itself, so the
#      entry that used to be reachable only through the Overview is a real sidebar navigation;
#   8. check the page shows the confirmed eight-band curve, the range and the wired saved-profile panel with the
#      Save profile action; take the page and band screenshots;
#   8a. open each wired device page in the same window and check its rows: Controls (gestures, earbud side, Reset),
#      Connections (multipoint, remembered sources), Case (four features, prompt language, the
#      read-back status), Sound and effects (LDAC, spatial audio), Comfort (the high-volume limiter, wearing
#      detection, Easy Chat, sound leak compensation) and Power (auto power off, the low battery prompt), About the
#      device (confirmed firmware, no diagnostics panel any more); take a screenshot of each page;
#   8b. the diagnostics page (#320): the modular Settings page offers one compact "Open diagnostics" row instead of
#      the old diagnostics panel, and that row opens the page. The page starts at its device step; Start capture runs
#      the three read-only probes with live "N of 3 probes" progress and Cancel. The review lists the three probe
#      rows (the virtual Liberty 4 Pro answers the state probe and stays silent for the battery and charging probes,
#      which are reported as unanswered instead of invented), warns about identifiers in the note, and the note the
#      scenario writes reaches the local archive only. Save ZIP writes through the debug-only path seam; the archive
#      is inspected for its manifest schema, typed probe statuses, note, frame count, redaction flags and the absence
#      of the control address or any serial number. The prefilled issue is opened only by its button, and the URL it
#      records is checked for absent identifiers; Copy logs moved here from the Settings panel; Done returns to the
#      device step. The confirmed sound-mode position is unchanged afterwards, so the probes wrote nothing;
#   9. Tab from the sidebar into the page until a band slider has focus, press Down/Up twice: the slider reports the
#      requested value, and after the pending-settle window the field still reports it - the request was confirmed
#      by a fresh snapshot instead of only echoed; restore the band and read the restored value the same way;
#  10. use the sidebar keyboard entries to return to My devices and then to Overview (Space/Enter), proving the
#      keyboard navigates the existing window; the same window and process stay throughout;
#  10a. open the wired Settings page from the sidebar with the keyboard and drive it: Tab reaches the Theme options,
#      Space saves the choice to openscl4-config.toml, the content scale and accent are saved the same way, the
#      notification area icon is turned on and off, and the home-screen editor moves a card and changes rows 4-6
#      (Sound and effects, Connections and Case) - the rows whose filtered position differs from the saved order's,
#      because that order also carries the Comfort and Power cards this backend does not fill; the session log shows
#      no second session opened by any of those changes, and the tray-menu choices and the tiles/scale view are not
#      offered while #268 owns those menu sections;
#  10b. the catalog actions (#301): open the existing Add device dialog, choose the exact model, check the dialog
#      does not offer the demo mode this catalog has no transport for, invoke the discovered paired device and check
#      the record is written to the isolated database, its card appears and connects through the test opener; open
#      the dialog again, choose a model whose substituted discovery still succeeds (`Life Q35`), reach its
#      paired-device step and close the dialog without adding - the cancelled discovery writes nothing; open the
#      dialog once more, choose the model whose substituted discovery is refused (`Q11i`, `A3005`) and check the
#      dialog shows the model's translated catalog message instead of English copy (#319), then close it without
#      adding - neither dialog writes a record it did not pair; then Forget the added record through its card's
#      confirmation dialog - Cancel keeps it, confirming releases the session and removes the card while the other
#      saved record stays - and take the dialog/failure/forgotten screenshots;
#  10c. start once more on a saved 1.x configuration (dark, rose, 125%, a moved card and the requested language, no
#      tray): the window opens in that language and shows the saved card order, and the start does not rewrite the
#      file;
#  10d. start once more on a fresh configuration for the model-sized pages: connect the saved Space One Pro record and
#      check its Sound mode page draws the ambient modes as tiles and that choosing one is confirmed by the session
#      (the tile's checked state moves, no error banner appears); then connect the saved P20i/P25i/R50i record and
#      check its Equalizer page shows the first factory preset chips with the "All profiles (22)" link, names the
#      confirmed one, shows the curve read-only with the page's own words and no band sliders, expands the whole
#      table, applies the Piano preset chip and names it as the confirmed profile on the Overview; the phase closes
#      the window and the process exits with success;
#  10e. start once more on a fresh configuration that shows the Quick presets block (the Full home-screen layout) and
#      connect the saved Liberty 4 Pro record: on the Equalizer page import two equalizer profiles through the
#      debug-only `OPENSCL4_PILOT_TEST_PROFILE_IMPORT_PATH` seam (the page's transfer panel sits below the window
#      viewport, so the scenario scrolls it into the accessibility tree first), confirm the import preview and its
#      typed note, apply one profile and read the confirmed curve from the band fields after the settle window, apply
#      the second one the same way, and export the library through `OPENSCL4_PILOT_TEST_PROFILE_EXPORT_PATH`; open the
#      existing Quick presets page through the Overview's own "All presets" shortcut, create a preset from the
#      confirmed settings, change the sound mode by keyboard and the curve by applying the second profile, then apply
#      the preset from its card and check the confirmed mode, the confirmed curve and the applied marks; the phase
#      closes the window and the process exits with success;
#  10f. the overview hero and the quick-toggle panel (#321), three times on a fresh configuration seeded with the
#      requested language, the application content scale (100/110/125 %, not the system DPI) and the saved
#      `overviewLayout`/`quickToggles` document: the hero landmark holds no toggle cell and only the identity and
#      battery row, the quick toggles are their own compact panel under it whose cells keep the bounded width and
#      the compact control height and whose long label elides instead of widening the strip, no page content is
#      clipped horizontally, and the seeded document is unchanged after the run; one screenshot and accessibility
#      tree per content scale;
#  10g. the overview grids and the home-screen editor (#322), three times on a fresh configuration seeded with the
#      requested language, the application content scale (100/110/125 %) and the saved full home-screen layout with
#      its hidden marker and the quick-toggle choice: the shortcut grid and the quick-toggle grid take their column
#      counts from the measured page width and the content scale, their cards keep the scaled minimum and the
#      bounded width, the seeded overviewLayout/quickToggles text keeps its format, the seeded document is not
#      rewritten by the start, no Overview content is clipped horizontally, and the editor opened from the Overview
#      lists only the blocks this backend fills: moving its row 4 lands the block between the saved positions of the
#      blocks it lists while the blocks it leaves out keep their places; one screenshot of the grids and one of the
#      editor per content scale;
#  10h. the two-column pages and the content scale (#341), six times on a fresh configuration seeded with the requested
#      language, the application content scale (100/110/125 %) and the light or dark theme: at 100 and 110 % the
#      appearance panel keeps its two columns, its aside is the right column and the Theme, Content scale and Device
#      color choices end before it; at 125 % the page folds into one column, the choices stay inside the window and the
#      aside follows the main column below them. The 125 % runs also drive the Equalizer, Quick presets and Comfort
#      pages: the equalizer's and the section page's asides start in the left column and a created preset card fills
#      the page. One screenshot of the settings page per scale and theme, and one of each page at 125 %;
#  10i. the page heading's breadcrumb (#343), six times on a fresh configuration seeded with the requested language,
#      the application content scale (100/110/125 %) and the theme (light/dark): the device name, the chevron and
#      the section name keep one vertical centre line (the acceptance allows one pixel between them), the
#      Overview's heading draws no breadcrumb, and its section name is absent from that page's tree; one
#      screenshot per scale and theme;
#  10j. the My devices cards (#342), on fresh configurations seeded with the requested language, theme and
#      application content scale (100/110/125 %): each run opens the virtual demo entry and the three saved records
#      the test opener seeds, measures every card landmark and the Open/Connect action inside it with UI Automation
#      at 1280 x 820 and at the minimum 800 x 700, checks each card keeps the scaled cell height and its action stays
#      inside the card's own rectangle, scrolls the Add card into the tree at the minimum width and checks the last
#      card row does not meet it, and the 125 % run clicks the saved Liberty 4 Pro card's Connect action to prove the
#      scaled action still works and the demo state is drawn; the dark theme repeats the 125 % cards at both window
#      sizes, and the screenshots name the scale, size and theme in the committed set; the empty state is the devices
#      page with no cards, which this window's pilot never reaches because its virtual entry is always offered, so the
#      headless component test covers it instead;
#  10k. the Sound mode aside (#355), in the same six seeded runs as 10h: the aside card draws its title, its
#      explanation and the three mode tips from its own text, every line is inside the window, the card is the right
#      column in the two-column arrangement and follows the one-column page at 125 %, and the window's own scroll
#      reaches the card's last line. The 800 x 700 minimum window repeats the scroll at every content scale and
#      checks every line is reached there too; one screenshot per run at each window size;
#  11. close the window with WM_CLOSE; the pilot exits with success, and the app's own log file
#      (`<config>/logs/openscl4.log`) shows exactly one session opened at a time and the last session closed before
#      the process left. The UIA tree alone cannot show session ownership, so that part of the evidence is the log
#      file, not a screenshot;
#  12. restart with the notification area on: WM_CLOSE hides the window and keeps the process, a second start of the
#      same app restores it, and the session log still shows one open and no second session. The tray Quit item is
#      not reachable through UI Automation, so that phase's process is ended by the harness; the quit path and its
#      session release are covered headlessly by the Rust tests.
#
# `-ReleaseWindow` checks the default launch without arguments on the virtual A3954. The modular
# diagnostics page and Settings entry, SOUND and DEVICE sidebar order and keyboard controls use
# the same backend as the compatibility flag. As in the
# pilot run checks, #358), the
# enabled, checked and toggled state the accessibility tree publishes for the appearance controls, Tab reaching the
# Segmented choices, Swatch, Toggle and CheckRow controls with Space acting on each and the choice landing in
# `openscl4-config.toml`, the app language list's Escape and arrow behaviour, and a second start on the Comfort device
# page whose settings-row Toggle takes focus through the same chain. The Theme, Content scale and Device color
# Segmented rows are then read on fresh configurations at every content scale and in both themes: the focused option's
# rectangle stays one option inside its group and Tab moves the ring from option to option, with one screenshot per
# scale and theme (#354). A third start on the Sound mode page checks the paragraph the section pages share with the
# pilot (#355). It runs the release path, not the pilot: the pilot's own keyboard checks stay in the pilot run, and the
# release checks are named separately. On Windows the release window's tray settings list battery, sound modes, the
# optional Airplane Mode and quick presets without an LDAC row; the device's Sound and effects page keeps its LDAC row
# and check (#442). The optional Airplane Mode CheckRow sits between Sound mode and Quick presets.
#
# `-PilotSettings` runs only the pilot window's Settings page (#354): the closed pilot is the other entry path into the
# same window and renders the same shared Settings page through the modular backend (#358), so the Theme, Content scale
# and Device color Segmented rows are read there too — one group per choice, separate option rectangles inside it, the
# focused option's rectangle inside the group, Tab moving the ring from option to option, Space and Enter choosing, and
# one screenshot per focused choice. It needs no device session and writes the pilot-named evidence
# (<set>-app-check-<language>-{checks,uia}.txt with <set>-<screenshot>-<language>.png).
#
# Evidence is written to -OutDir. `-EvidenceSet 304` names a committed set the way docs/images/ and docs/evidence/
# already carry it: the screenshots become 304-<name>-<language>.png and the logs
# 304-app-check-<language>-{checks,uia}.txt, so every "saved ..." line in the log names a committed file. Without
# -EvidenceSet the files keep the language-first names the other branches committed: the integration-1.3 evidence
# (`integration-1.3-<language>-*.txt` with `docs/images/integration-1.3-*.png`, #272), #299's app settings evidence
# (`299-app-check-<language>-*.txt` with `docs/images/app-settings-*.png`), #304's own set and #321's overview
# evidence (`321-app-check-<language>-{checks,uia}.txt` with `docs/images/321-overview-*.png`). A release-window run
# of the same set writes `<EvidenceSet>-release-app-check-<language>-{checks,uia}.txt` beside the pilot logs and its
# `release-*` screenshots, so one set can carry both scenarios of one merged tree. Exits 1 on a failed
# check. Windows, PowerShell 7, a built desktop binary and the Windows UI Automation assemblies are required. The
# debug-only `OPENSCL4_PILOT_TEST_EXPORT_PATH` names the diagnostics archive instead of opening the platform save
# dialog, `OPENSCL4_PILOT_TEST_OPEN_URI_PATH` records the diagnostics issue URL instead of opening a browser, and
# `OPENSCL4_PILOT_TEST_PROFILE_IMPORT_PATH` / `OPENSCL4_PILOT_TEST_PROFILE_EXPORT_PATH` name the Equalizer page's
# profiles file instead of the platform open/save dialogs.
#
# Example:
#   pwsh scripts/pilot-app-check.ps1 -Language en -ExePath D:\OpenSCL4-target\272\debug\openscl4.exe
#   pwsh scripts/pilot-app-check.ps1 -Language en -EvidenceSet 304 -ExePath D:\OpenSCL4-target\304\debug\openscl4.exe
#   pwsh scripts/pilot-app-check.ps1 -Language en -EvidenceSet 321 -ExePath D:\OpenSCL4-target\321\debug\openscl4.exe
#   pwsh scripts/pilot-app-check.ps1 -Language en -EvidenceSet 322 -ExePath D:\OpenSCL4-target\322\debug\openscl4.exe
#   pwsh scripts/pilot-app-check.ps1 -Language en -EvidenceSet 320 -ExePath D:\OpenSCL4-target\320\debug\openscl4.exe
#   pwsh scripts/pilot-app-check.ps1 -Language en -EvidenceSet 343 -ExePath D:\OpenSCL4-target\343\debug\openscl4.exe
#   pwsh scripts/pilot-app-check.ps1 -Language en -EvidenceSet 342 -ExePath D:\OpenSCL4-target\342\debug\openscl4.exe
#   pwsh scripts/pilot-app-check.ps1 -Language en -EvidenceSet wave3 -ExePath D:\OpenSCL4-target\wave3-integration\debug\openscl4.exe
#   pwsh scripts/pilot-app-check.ps1 -Language en -EvidenceSet wave3 -ReleaseWindow -ExePath D:\OpenSCL4-target\wave3-integration\debug\openscl4.exe
#   pwsh scripts/pilot-app-check.ps1 -Language en -EvidenceSet 354-pilot -PilotSettings -ExePath D:\OpenSCL4-target\354\debug\openscl4.exe

$ErrorActionPreference = 'Stop'
# Shared postcondition helpers (#312): a deletion wait reports whether it really observed the condition and scans the
# whole scrollable page instead of treating one viewport (or a timed-out wait) as proof of absence.
. (Join-Path $PSScriptRoot 'uia-postconditions.ps1')
if ($ReleaseSettingsOnly) {
    $ReleaseWindow = $true
    if (-not $EvidenceSet) { $EvidenceSet = 'settings-only' }
}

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
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr window);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr window, int command);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Rect rectangle);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint flags);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool AttachThreadInput(uint attach, uint attachTo, bool doAttach);
    [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hWnd, uint message, IntPtr wParam, IntPtr lParam);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr window, IntPtr deviceContext, uint flags);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint dx, uint dy, uint data, UIntPtr extra);
    [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr value);
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
}
'@
# The wheel helper below turns window-relative points into screen coordinates, so the process must be DPI aware
# before it reads any window rectangle: at 125% an unaware process reports the rectangle 1.25 times too small and the
# wheel would land beside the page. -4 is PER_MONITOR_AWARE_V2; the older call covers Windows before 10 1703.
if (-not [PilotApp]::SetProcessDpiAwarenessContext([IntPtr](-4))) {
    [PilotApp]::SetProcessDPIAware() | Out-Null
}

# The scenario drives the app through the system's keyboard input, so the pilot window has to be the foreground
# window. Another OpenSCL4 pilot or another run of this harness on the same machine takes the foreground during the
# drive and loses exactly the Tab/Space checks, so refuse to start instead of writing evidence that describes the
# machine's window focus instead of the app. The one owner runs one harness at a time.
$otherPilots = @(Get-Process -Name 'openscl4' -ErrorAction SilentlyContinue)
# The shell that started this run names the script in its own command line, so it is not another harness: skip this
# process and every ancestor that launched it.
$ownTree = @($PID)
$walker = $PID
for ($depth = 0; $depth -lt 16; $depth++) {
    $parent = (Get-CimInstance Win32_Process -Filter "ProcessId=$walker" -ErrorAction SilentlyContinue).ParentProcessId
    if (-not $parent -or $ownTree -contains [int]$parent) { break }
    $ownTree += [int]$parent
    $walker = [int]$parent
}
$otherHarnesses = @(Get-CimInstance Win32_Process -Filter "Name='pwsh.exe'" -ErrorAction SilentlyContinue |
    Where-Object { $ownTree -notcontains $_.ProcessId -and $_.CommandLine -match 'pilot-app-check' })
if ($otherPilots.Count -gt 0 -or $otherHarnesses.Count -gt 0) {
    $rivals = @($otherPilots | ForEach-Object { "openscl4:$($_.Id)" }) + @($otherHarnesses | ForEach-Object { "harness:$($_.ProcessId)" })
    throw "another OpenSCL4 pilot or UI Automation run is active ($($rivals -join ', ')); this scenario needs the machine's window focus"
}
$repoRoot = Split-Path -Parent $PSScriptRoot
if (-not $ExePath) { $ExePath = Join-Path $repoRoot 'target/debug/openscl4.exe' }
$ExePath = (Resolve-Path -LiteralPath $ExePath).Path
if (-not $OutDir) { $OutDir = Join-Path $repoRoot ".local/pilot-app-check/$Language" }
New-Item -ItemType Directory -Force $OutDir | Out-Null
$configDirectory = Join-Path ([System.IO.Path]::GetTempPath()) ("openscl4-pilot-app-" + [guid]::NewGuid().ToString('n'))
New-Item -ItemType Directory -Force $configDirectory | Out-Null
# The main scenario ends by closing the window, so this configuration keeps the app out of the notification area
# (`tray = false`); the tray phase below runs it with the icon on and proves hide-to-tray and restore. The release
# window starts with the icon on (`tray = true`), because that is what makes its Settings page draw the CheckRows;
# the release scenario never turns the icon off and ends its own process.
$traySetting = if ($ReleaseWindow) { 'true' } else { 'false' }
Set-Content -Path (Join-Path $configDirectory 'openscl4-config.toml') -Value @"
language = "$Language"
tray = $traySetting
closeToTray = false
"@ -Encoding utf8
# The library phase's Equalizer-page files. The seam is given a file name, not an absolute path: the window never
# shows the path (only the typed notes), and both files sit in the process's working directory, the repository.
$profileImportName = "profiles-$Language-import.json"
$profileExportName = "profiles-$Language-export.json"
$profileName = '304 road'
$altProfileName = '304 alt'
$presetName = '304'
# The Quit button below the tray-item rows marks the bottom of the Settings list during a full-page scan.
$quitLabel = if ($Language -eq 'ru') { 'Выйти из OpenSCL4' } else { 'Quit OpenSCL4' }
$profileGains = @(1.6, -2.4, 3.0, 0.0, -1.5, 2.2, -3.8, 4.1)
$altProfileGains = @(-3.0, 1.0, 2.0, 4.0, -1.0, 0.5, -2.5, 3.5)

$checks = New-Object System.Collections.Generic.List[string]
$failures = New-Object System.Collections.Generic.List[string]
$log = New-Object System.Collections.Generic.List[string]
# The committed evidence names: a set written with -EvidenceSet is named exactly as the branch commits it, so the
# "saved ..." lines inside the UIA log and the files beside it agree. Without -EvidenceSet the language-first names
# the other branches committed stay unchanged.
function Evidence-Name([string]$kind) {
    # The release-window scenario writes its own logs under the same set name, with the scenario segment the pilot
    # logs do not carry, so a set can hold both runs: <EvidenceSet>-release-app-check-<language>-<kind>.txt.
    $scenario = if ($ReleaseWindow) { '-release' } else { '' }
    if ($EvidenceSet) { return "$EvidenceSet$scenario-app-check-$Language-$kind.txt" }
    return "$Language$scenario-$kind.txt"
}
function Screenshot-Name([string]$name) {
    if ($EvidenceSet) { return "$EvidenceSet-$name-$Language.png" }
    return "$Language-$name.png"
}
# The Tab/theme/content-scale/tray checks drive the window's keyboard focus chain. On a machine whose keyboard
# focus delivery is broken (a clean master binary fails them identically) they are an environment blocker, not a
# product failure: the check result still says FAIL and is never counted as a pass, but it is labelled so the run's
# only remaining failures are identifiable as the platform's keyboard focus.
$keyboardFocusCheckNames = @(
    'Tab reaches a band slider from the sidebar',
    'Tab from the sidebar reaches the Theme choice',
    'Tab reaches the next theme option',
    'Space on the Theme choice saves the light theme',
    'the next Theme option saves the dark theme',
    'Space on the content scale saves 125%',
    'Space on an accent swatch saves the accent',
    'Tab reaches the notification area choice',
    'Space turns the notification area icon on and saves it',
    # The release-window scenario's checks that read the window's keyboard focus delivery (#346).
    'Tab reaches the next theme option again',
    'Space on a Theme option saves the light theme',
    'Enter on the next Theme option saves the dark theme',
    'Tab reaches a Content scale option',
    'Tab reaches the 125% content scale option',
    'Space on a Content scale option saves 125%',
    'Tab reaches an accent Swatch',
    'Space on an accent Swatch saves the accent',
    'Tab reaches a device-picture Segmented option',
    'Tab reaches a Sound modes Segmented option',
    'Space on a Sound modes option saves the choice',
    'Tab reaches the one-earbud badge Toggle',
    'Enter on the one-earbud badge Toggle saves it',
    'Tab reaches the app language Select',
    'Tab reaches the notification area Toggle',
    'Tab reaches a tray item CheckRow',
    'Space on a tray item CheckRow saves the unchecked state',
    'Space on the tray item CheckRow saves the checked state again',
    'Tab reaches the quick-presets CheckRow',
    'Space on the quick-presets CheckRow saves the unchecked state',
    'Tab reaches the modes CheckRow',
    'Tab reaches the Airplane Mode CheckRow',
    'Space on the Airplane Mode CheckRow saves the unchecked state',
    'the Airplane Mode CheckRow publishes the changed checked state',
    'Space on the Airplane Mode CheckRow saves the checked state again',
    'Tab reaches the close-to-notification-area Toggle',
    'Tab reaches a shared Toggle on a device page',
    'Space acts on a device page Toggle'
)
# A check whose name carries its own case still reads the window's keyboard focus delivery: the release window's
# possible-failures list is fixed, and the per-scale and per-theme geometry runs (#354) name their case in the check.
$keyboardFocusCheckPatterns = @(
    '^Focus reaches the first .* option at content scale ',
    '^Tab reaches the .* option at content scale ',
    '^Tab moves the focus ring to the next .* option at content scale ',
    '^the focused .* option is one option inside its group at content scale ',
    # The pilot window's Settings focus-ring pass (#354) names its entry path in every keyboard check.
    '^Focus reaches the first .* option in the pilot window$',
    '^Tab moves the focus ring to the next .* option in the pilot window$',
    '^the focused .* option is one option inside its group in the pilot window$',
    '^(Space|Enter) on a (Theme|Content scale|Device color) option .* in the pilot window$',
    '^Enter on the theme-following Device color option .* in the pilot window$'
)
# The committed evidence must not name this machine: absolute worktree, configuration, output and temporary paths
# become placeholders, and the diagnostics archive is already named by its file name only.
function Scrub([string]$text) {
    if ([string]::IsNullOrEmpty($text)) { return $text }
    $result = $text
    foreach ($pair in @(
        @($OutDir, '<out>'),
        @($configDirectory, '<config>'),
        @($repoRoot, '<worktree>'),
        @((Get-Location).Path, '<worktree>'),
        @([System.IO.Path]::GetTempPath(), '<temp>')
    )) {
        if (-not [string]::IsNullOrEmpty($pair[0])) {
            $result = $result.Replace($pair[0], $pair[1])
        }
    }
    return $result
}
function Is-Keyboard-Focus-Check([string]$name) {
    if ($keyboardFocusCheckNames -contains $name) { return $true }
    foreach ($pattern in $keyboardFocusCheckPatterns) {
        if ($name -match $pattern) { return $true }
    }
    return $false
}
function Check([string]$name, [bool]$condition) {
    if ($condition) { $checks.Add("PASS $name"); Write-Output "PASS $name" }
    elseif (Is-Keyboard-Focus-Check $name) {
        $checks.Add("FAIL(keyboard-focus) $name"); $failures.Add($name); Write-Output "FAIL(keyboard-focus) $name"
    }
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
    Ensure-Window
    $log.Add("=== $title ===")
    $all = $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
    foreach ($element in $all) { $log.Add('  ' + (Describe $element)) }
    return ($all | ForEach-Object { Describe $_ }) -join "`n"
}
# Waits until the window's automation tree contains the pattern; the polls are not logged, the caller records the
# tree its checks read. A fixed sleep is not enough on a loaded machine: the page is ready when its controls appear.
function Read-Tree {
    Ensure-Window
    $all = $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
    return ($all | ForEach-Object { Describe $_ }) -join "`n"
}
function Wait-Tree([string]$namePattern, [int]$timeoutSeconds = 15) {
    $deadline = (Get-Date).AddSeconds($timeoutSeconds)
    $tree = ''
    while ((Get-Date) -lt $deadline) {
        $tree = Read-Tree
        if ($tree -match $namePattern) { return $tree }
        Start-Sleep -Milliseconds 250
    }
    return $tree
}
# Waits until the tree satisfies the condition, so a check that asserts a whole state does not race a fixed sleep.
function Wait-Tree-Condition([scriptblock]$condition, [int]$timeoutSeconds = 20) {
    $deadline = (Get-Date).AddSeconds($timeoutSeconds)
    $tree = ''
    while ((Get-Date) -lt $deadline) {
        $tree = Read-Tree
        if (& $condition $tree) { return $tree }
        Start-Sleep -Milliseconds 300
    }
    return $tree
}
# The card's name also appears as the editor title. Its description and Done button identify the editor itself.
function Close-NewPresetEditor([string]$case = '') {
    $description = if ($Language -eq 'ru') { 'Пресет применяет только отмеченные настройки. Изменения выбора сохраняются сразу.' } else { 'Only selected settings are applied with this preset. Changes to this selection are saved immediately.' }
    $done = if ($Language -eq 'ru') { 'Готово' } else { 'Done' }
    $createPreset = if ($Language -eq 'ru') { 'Создать пресет' } else { 'Create preset' }
    $createPresetPattern = '(?m)^' + [regex]::Escape("Button name='$createPreset'") + '$'
    $descriptionPattern = '(?m)^' + [regex]::Escape("Text name='$description'") + '$'
    $donePattern = '(?m)^' + [regex]::Escape("Button name='$done'") + '$'
    $editor = Wait-Tree-Confirmed -Condition {
        param($tree)
        ($tree -match $descriptionPattern) -and ($tree -match $donePattern)
    } -TimeoutSeconds 20
    Check "the preset editor opens after creating the preset$case" $editor.Confirmed
    if (-not $editor.Confirmed) { throw "the preset editor did not appear$case" }

    $doneInvoked = Invoke-Named (Name-Pattern $done)
    $editorClosed = Wait-Tree-Confirmed -Condition {
        param($tree)
        ($tree -match $createPresetPattern) -and ($tree -notmatch $descriptionPattern) -and ($tree -notmatch $donePattern)
    } -TimeoutSeconds 10
    $closed = $doneInvoked -and $editorClosed.Confirmed
    Check "the preset editor closes with Done after the preset is saved$case" $closed
    if (-not $closed) { throw "Done did not close the preset editor$case" }
}
function Save-Screenshot([string]$name, [IntPtr]$windowHandle = [IntPtr]::Zero) {
    if ($windowHandle -eq [IntPtr]::Zero) { $windowHandle = $handle }
    Ensure-Window
    $rectangle = New-Object PilotApp+Rect
    [PilotApp]::GetWindowRect($windowHandle, [ref]$rectangle) | Out-Null
    $width = $rectangle.Right - $rectangle.Left
    $height = $rectangle.Bottom - $rectangle.Top
    if ($width -le 0 -or $height -le 0) { $log.Add("skipped $Language-$name.png: the window has no size"); return }
    $bitmap = New-Object System.Drawing.Bitmap $width, $height
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $deviceContext = $graphics.GetHdc()
    [PilotApp]::PrintWindow($windowHandle, $deviceContext, 2) | Out-Null
    $graphics.ReleaseHdc($deviceContext)
    $graphics.Dispose()
    $path = Join-Path $OutDir (Screenshot-Name $name)
    $bitmap.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
    $bitmap.Dispose()
    # The log must be reproducible on another machine, so it names the file, not this machine's absolute path.
    $log.Add("saved " + (Screenshot-Name $name))
}
function Find-Element([string]$namePattern) {
    $all = $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
    foreach ($element in $all) {
        if ($element.Current.Name -match $namePattern) { return $element }
    }
    return $null
}
# Finds one control by its exact name and control type, so the overview hero and panel landmarks are told apart from
# the page's other groups even when their names repeat in the sidebar or a card.
function Find-Control([string]$name, $controlType) {
    $all = $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
    foreach ($element in $all) {
        if ($element.Current.ControlType -eq $controlType -and $element.Current.Name -eq $name) { return $element }
    }
    return $null
}
function Find-Group([string]$name) {
    return (Find-Control $name ([System.Windows.Automation.ControlType]::Group))
}
# A UIA element's rectangle in the window's logical pixels: UI Automation reports physical pixels at the window's DPI.
function Logical-Rect($element, [double]$dpi) {
    $bounds = $element.Current.BoundingRectangle
    [pscustomobject]@{
        Left = $bounds.Left / $dpi
        Top = $bounds.Top / $dpi
        Width = $bounds.Width / $dpi
        Height = $bounds.Height / $dpi
        Right = $bounds.Right / $dpi
        Bottom = $bounds.Bottom / $dpi
    }
}
# Whether a drawn rectangle stays inside another one, allowing the element tree's whole-pixel rounding.
function Test-Rect-Contains($outer, $inner) {
    ($inner.Left -ge $outer.Left - 2) -and ($inner.Right -le $outer.Right + 2) -and
    ($inner.Top -ge $outer.Top - 2) -and ($inner.Bottom -le $outer.Bottom + 2)
}
function Focus-Named([string]$namePattern) {
    Ensure-Foreground
    # A focus request can race the page's layout swap: retry until the element really holds the focus, so the key
    # the caller sends next reaches it instead of the control the page just left.
    for ($attempt = 0; $attempt -lt 5; $attempt++) {
        $element = Find-Element $namePattern
        if ($null -eq $element) { Start-Sleep -Milliseconds 300; continue }
        try { $element.SetFocus() } catch { Start-Sleep -Milliseconds 300; continue }
        Start-Sleep -Milliseconds 300
        $focused = [System.Windows.Automation.AutomationElement]::FocusedElement
        if ($null -ne $focused -and $focused.Current.Name -match $namePattern) { return $true }
    }
    return $false
}
# Brings the window back on screen if a desktop action minimized or hid it, so the scenario asserts the app's own
# state instead of failing on a lost window. SHOW_RESTORE = 9, SHOW = 5.
function Ensure-Window {
    if ($null -eq $window) { return }
    $target = [IntPtr]::Zero
    try { $target = [IntPtr]$window.Current.NativeWindowHandle } catch { return }
    if ($target -eq [IntPtr]::Zero) { return }
    if ([PilotApp]::IsIconic($target)) {
        [PilotApp]::ShowWindow($target, 9) | Out-Null
        Start-Sleep -Milliseconds 400
    } elseif (-not [PilotApp]::IsWindowVisible($target)) {
        [PilotApp]::ShowWindow($target, 5) | Out-Null
        Start-Sleep -Milliseconds 400
    }
}
# Sends one keyboard event to the app: re-asserts the window's foreground right before the key, so a background
# editor, the console or another window that took the foreground cannot swallow a navigation or a slider arrow.
function Ensure-Foreground {
    Ensure-Window
    if ($null -eq $window) { return }
    $target = [IntPtr]::Zero
    try { $target = [IntPtr]$window.Current.NativeWindowHandle } catch { return }
    if ($target -eq [IntPtr]::Zero -or -not [PilotApp]::IsWindowVisible($target)) { return }
    if ([PilotApp]::GetForegroundWindow() -eq $target) { return }
    $currentThread = [PilotApp]::GetCurrentThreadId()
    $windowThread = 0
    [PilotApp]::GetWindowThreadProcessId($target, [ref]$windowThread) | Out-Null
    [PilotApp]::AttachThreadInput($currentThread, $windowThread, $true) | Out-Null
    [PilotApp]::SetForegroundWindow($target) | Out-Null
    [PilotApp]::AttachThreadInput($currentThread, $windowThread, $false) | Out-Null
    Start-Sleep -Milliseconds 150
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
    Ensure-Foreground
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
# Polls the saved settings file until it contains the pattern. The page saves the choice at once, so a loaded machine
# only delays the write; a fixed sleep would turn that delay into a false failure instead of waiting for the save the
# scenario means to check.
function Wait-Config([string]$pattern, [int]$timeoutSeconds = 10) {
    $deadline = (Get-Date).AddSeconds($timeoutSeconds)
    while ((Get-Date) -lt $deadline) {
        if ((Get-Content -LiteralPath $settingsConfig -Raw) -match $pattern) { return $true }
        Start-Sleep -Milliseconds 200
    }
    return $false
}
function Find-Pattern-Element([string]$namePattern, $patternType) {
    $all = $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
    foreach ($element in $all) {
        if ($element.Current.Name -notmatch $namePattern) { continue }
        $pattern = $null
        if ($element.TryGetCurrentPattern($patternType, [ref]$pattern)) { return $element }
    }
    return $null
}
# Every matching element in the window's automation tree order, so a check can name a repeated control by its row.
function Find-Pattern-Elements([string]$namePattern, $patternType) {
    $found = New-Object System.Collections.Generic.List[object]
    $all = $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
    foreach ($element in $all) {
        if ($element.Current.Name -notmatch $namePattern) { continue }
        $pattern = $null
        if ($element.TryGetCurrentPattern($patternType, [ref]$pattern)) { $found.Add($element) }
    }
    return $found
}
# Invokes the element at a zero-based position among the matches, as the layout editor's per-row buttons repeat.
function Invoke-Named-At([string]$namePattern, [int]$position) {
    Ensure-Foreground
    $elements = @(Find-Pattern-Elements $namePattern ([System.Windows.Automation.InvokePattern]::Pattern))
    if ($elements.Count -le $position) { return $false }
    $pattern = $null
    if ($elements[$position].TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern, [ref]$pattern)) {
        $pattern.Invoke(); Start-Sleep -Milliseconds 500; return $true
    }
    return $false
}
# The card actions are found by the model code the card names, never by their position: the saved cards are ordered by
# the user's own catalog order (#301), so an index would invoke the action of another record.
function Find-Card-Action([string]$code, [string]$action) {
    $all = $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
    $cardCode = ''
    foreach ($element in $all) {
        $name = $element.Current.Name
        if ($name -match '^SOUNDCORE · (.+)$') { $cardCode = $Matches[1]; continue }
        if ($cardCode -eq $code -and $element.Current.ControlType -eq [System.Windows.Automation.ControlType]::Button -and $name -eq $action) { return $element }
    }
    return $null
}
function Invoke-Card-Action([string]$code, [string]$action) {
    $element = Find-Card-Action $code $action
    if ($null -eq $element) { return $false }
    $pattern = $null
    if ($element.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern, [ref]$pattern)) {
        $pattern.Invoke(); Start-Sleep -Milliseconds 500; return $true
    }
    return $false
}
function Wait-Card-Action([string]$code, [string]$action, [int]$timeoutSeconds = 20) {
    $deadline = (Get-Date).AddSeconds($timeoutSeconds)
    while ((Get-Date) -lt $deadline) {
        if ($null -ne (Find-Card-Action $code $action)) { return $true }
        Start-Sleep -Milliseconds 300
    }
    return $false
}
# The home-screen order saved in openscl4-config.toml: block ids in order, hidden ones prefixed with "!". A start
# that saved no edit has no entry, so the caller sees an empty list rather than a stale default.
function Saved-Layout([string]$Path) {
    $text = Get-Content -LiteralPath $Path -Raw
    $match = [regex]::Match($text, 'overviewLayout = "([^"]*)"')
    if (-not $match.Success) { return @() }
    return @($match.Groups[1].Value.Split(','))
}
function Toggle-Named([string]$namePattern) {
    Ensure-Foreground
    $element = Find-Pattern-Element $namePattern ([System.Windows.Automation.TogglePattern]::Pattern)
    if ($null -eq $element) { return $false }
    $pattern = $null
    if ($element.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$pattern)) {
        $pattern.Toggle(); Start-Sleep -Milliseconds 500; return $true
    }
    return $false
}
# A control's drawn selection state, as the accessibility tree publishes it. The checked state is only published by
# elements that also declare themselves checkable, so a control that draws a selection yet returns $null here is a
# state assistive technology cannot read.
function Toggle-State([string]$namePattern) {
    $element = Find-Pattern-Element $namePattern ([System.Windows.Automation.TogglePattern]::Pattern)
    if ($null -eq $element) { return $null }
    $pattern = $null
    if ($element.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$pattern)) {
        return [string]$pattern.Current.ToggleState
    }
    return $null
}
# The checked state of each named element in the given order, so one choice group is read as one list.
function Toggle-States([string[]]$namePatterns) {
    $states = New-Object System.Collections.Generic.List[string]
    foreach ($pattern in $namePatterns) { $states.Add($(Toggle-State "^$([regex]::Escape($pattern))$")) }
    return @($states)
}
# An edit control by the accessible name the shared input publishes, instead of by its position.
function Find-Edit-Named([string]$namePattern) {
    $all = $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
    foreach ($element in $all) {
        if ($element.Current.ControlType -eq [System.Windows.Automation.ControlType]::Edit -and $element.Current.Name -match $namePattern) { return $element }
    }
    return $null
}
# Sets a slider through UI Automation's range value pattern, the way assistive technology writes one: the window
# has to accept the number through its accessibility action, not through a synthetic drag or an arrow key.
function Set-Slider-Value([string]$namePattern, [double]$value) {
    Ensure-Foreground
    $element = Find-Slider $namePattern
    if ($null -eq $element) { return $false }
    $pattern = $null
    if ($element.TryGetCurrentPattern([System.Windows.Automation.RangeValuePattern]::Pattern, [ref]$pattern)) {
        try {
            $pattern.SetValue($value)
            Start-Sleep -Milliseconds 500
            return $true
        } catch { return $false }
    }
    return $false
}
# Opens a drop-down through its expand pattern; its rows are published in the same accessibility tree.
function Expand-Select([string]$namePattern) {
    Ensure-Foreground
    $element = Find-Pattern-Element $namePattern ([System.Windows.Automation.ExpandCollapsePattern]::Pattern)
    if ($null -eq $element) { return $null }
    $pattern = $null
    if ($element.TryGetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern, [ref]$pattern)) {
        try { $pattern.Expand(); Start-Sleep -Milliseconds 800; return $element } catch { return $null }
    }
    return $null
}
function Collapse-Select($element) {
    if ($null -eq $element) { return $false }
    $pattern = $null
    if ($element.TryGetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern, [ref]$pattern)) {
        try { $pattern.Collapse(); Start-Sleep -Milliseconds 500; return $true } catch { return $false }
    }
    return $false
}
# The window rectangle in physical pixels, from the window the scenario drives.
function Window-Rectangle {
    Ensure-Window
    $rectangle = New-Object PilotApp+Rect
    [PilotApp]::GetWindowRect($handle, [ref]$rectangle) | Out-Null
    return $rectangle
}
# Every element the tree publishes that is laid out beyond the window is a control a long translation or a row that
# does not flow has pushed out. Offscreen (clipped) elements are skipped: the window does not draw them at all.
function Outside-Window-Elements {
    $rectangle = Window-Rectangle
    $all = $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
    $problems = New-Object System.Collections.Generic.List[string]
    foreach ($element in $all) {
        if ($element.Current.IsOffscreen) { continue }
        $bounds = $element.Current.BoundingRectangle
        if ($bounds.IsEmpty) { continue }
        if ($bounds.Right -gt $rectangle.Right + 1 -or $bounds.Left -lt $rectangle.Left - 1) {
            $problems.Add("$($element.Current.ControlType.ProgrammaticName) '$($element.Current.Name)' at $([int]$bounds.Left)..$([int]$bounds.Right)")
        }
    }
    return ($problems -join '; ')
}
# A setting row as a flow: its switch keeps its label beside it inside the window instead of being pushed out by a
# wrapped translation, and the label text does not run over the switch.
function Row-Flow-Violations {
    $rectangle = Window-Rectangle
    $all = $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
    $problems = New-Object System.Collections.Generic.List[string]
    foreach ($element in $all) {
        if ($element.Current.ControlType -ne [System.Windows.Automation.ControlType]::Switch) { continue }
        if ($element.Current.IsOffscreen) { continue }
        $label = $element.Current.Name
        $action = $element.Current.BoundingRectangle
        if ($action.IsEmpty) { continue }
        if ($action.Right -gt $rectangle.Right - 8) {
            $problems.Add("${label}: the switch is pushed out of the window")
            continue
        }
        $labelText = $null
        foreach ($candidate in $all) {
            if ($candidate.Current.ControlType -eq [System.Windows.Automation.ControlType]::Text -and $candidate.Current.Name -eq $label -and -not $candidate.Current.IsOffscreen) { $labelText = $candidate; break }
        }
        if ($null -eq $labelText) {
            $problems.Add("${label}: the switch's label is not in the tree")
            continue
        }
        $text = $labelText.Current.BoundingRectangle
        if (-not $text.IsEmpty -and $text.Right -gt $action.Left) {
            $problems.Add("${label}: the label runs under the switch")
        }
    }
    return ($problems -join '; ')
}
function Invoke-Named([string]$namePattern) {
    Ensure-Foreground
    $element = Find-Pattern-Element $namePattern ([System.Windows.Automation.InvokePattern]::Pattern)
    if ($null -eq $element) { return $false }
    $pattern = $null
    if ($element.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern, [ref]$pattern)) {
        $pattern.Invoke(); Start-Sleep -Milliseconds 500; return $true
    }
    return $false
}
function Open-Named([string]$namePattern) {
    Ensure-Foreground
    $element = Find-Element $namePattern
    if ($null -eq $element) { return $false }
    $pattern = $null
    if ($element.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern, [ref]$pattern)) {
        $pattern.Invoke(); Start-Sleep -Seconds 2; return $true
    }
    return $false
}
function Focused-Element {
    return [System.Windows.Automation.AutomationElement]::FocusedElement
}
function Element-Value($element) {
    if ($null -eq $element) { return $null }
    $pattern = $null
    if ($element.TryGetCurrentPattern([System.Windows.Automation.RangeValuePattern]::Pattern, [ref]$pattern)) { return $pattern.Current.Value }
    return $null
}
# The band field below a slider shows the same value as a number in the window's language; the field's text is read
# through its value pattern, so the check does not depend on Slint parsing the accessible value into a decimal.
function Field-Text([string]$sliderName) {
    $all = $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
    foreach ($element in $all) {
        if ($element.Current.ControlType -eq [System.Windows.Automation.ControlType]::Edit -and $element.Current.Name.StartsWith($sliderName + ',')) {
            $pattern = $null
            if ($element.TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern, [ref]$pattern)) {
                $value = $pattern.Current.Value
                if (-not [string]::IsNullOrWhiteSpace($value)) { return $value }
            }
        }
    }
    return $null
}
function Parse-Value([string]$text) {
    if ([string]::IsNullOrWhiteSpace($text)) { return $null }
    return [double]($text.Replace(',', '.').Replace([string][char]0x2212, '-'))
}
function Wait-Field-Value([string]$sliderName, [double]$expected, [int]$timeoutSeconds = 20) {
    $deadline = (Get-Date).AddSeconds($timeoutSeconds)
    while ((Get-Date) -lt $deadline) {
        $value = Parse-Value (Field-Text $sliderName)
        if ($null -ne $value -and [math]::Abs($value - $expected) -lt 0.01) { return $true }
        Start-Sleep -Milliseconds 300
    }
    return $false
}
function Focused-Slider([string]$namePattern) {
    $element = Focused-Element
    if ($null -eq $element) { return $null }
    if ($element.Current.ControlType -eq [System.Windows.Automation.ControlType]::Slider -and $element.Current.Name -match $namePattern) { return $element }
    return $null
}
# The bound is generous on purpose: every device page in the sidebar is one more Tab stop before the page content,
# and a model whose state reports more pages must not run out of the bound before the slider the scenario means to
# reach. The loop still requires the keyboard focus itself to land on a band slider.
function Tab-Until-Slider([string]$namePattern, [int]$times = 80) {
    for ($index = 0; $index -lt $times; $index++) {
        [PilotApp]::keybd_event(0x09, 0, 0, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 70
        [PilotApp]::keybd_event(0x09, 0, 2, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 180
        $slider = Focused-Slider $namePattern
        if ($null -ne $slider) { return $slider }
    }
    return $null
}
function Wait-Element-Value($element, [double]$expected, [int]$timeoutSeconds = 20) {
    $deadline = (Get-Date).AddSeconds($timeoutSeconds)
    while ((Get-Date) -lt $deadline) {
        $value = Element-Value $element
        if ($null -ne $value -and [math]::Abs($value - $expected) -lt 0.01) { return $true }
        Start-Sleep -Milliseconds 300
    }
    return $false
}
# Scrolls the page under the pointer. It is the only way to reach a control below the viewport: the accessibility
# tree of a clipped page excludes the subtrees outside it, so a control the scenario means to use has to be scrolled
# into view before it can be read or invoked. Positive notches travel down the page, negative ones up.
function Scroll-Window([int]$notches) {
    if ($notches -eq 0 -or $null -eq $handle -or $handle -eq [IntPtr]::Zero) { return }
    Ensure-Foreground
    $rectangle = New-Object PilotApp+Rect
    [PilotApp]::GetWindowRect($handle, [ref]$rectangle) | Out-Null
    $width = $rectangle.Right - $rectangle.Left
    $height = $rectangle.Bottom - $rectangle.Top
    if ($width -le 0 -or $height -le 0) { return }
    # The pointer goes into the page column: away from the sidebar and from the scroll bar's gutter.
    [PilotApp]::SetCursorPos($rectangle.Left + [int]($width * 0.55), $rectangle.Top + [int]($height * 0.6)) | Out-Null
    Start-Sleep -Milliseconds 200
    $steps = [Math]::Abs($notches)
    $delta = if ($notches -gt 0) { -120 } else { 120 }
    # The data field is unsigned; one notch is 120, and a negative delta travels as its two's complement.
    $data = [BitConverter]::ToUInt32([BitConverter]::GetBytes([int32]$delta), 0)
    for ($index = 0; $index -lt $steps; $index++) {
        [PilotApp]::mouse_event(0x0800, 0, 0, $data, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 120
    }
    Start-Sleep -Milliseconds 500
}
function Scroll-Top {
    Scroll-Window -16
}
# Returns the tree once the pattern is in it, walking the page from the top one notch at a time. The caller gets the
# tree its checks read, so a control below the viewport is never asserted from a stale page.
function Scroll-Tree([string]$namePattern, [int]$maxNotches = 16) {
    if ($null -eq $handle -or $handle -eq [IntPtr]::Zero) { return (Read-Tree) }
    Scroll-Top
    $tree = ''
    for ($index = 0; $index -le $maxNotches; $index++) {
        $tree = Read-Tree
        if ($tree -match $namePattern) { return $tree }
        Scroll-Window 1
    }
    return (Read-Tree)
}
# Scrolls and re-reads until the pattern is in the tree: a page that republishes its panels resets the scroll
# position, so a scrolled control can be out of the tree for a moment after the state behind it changed.
function Scroll-Until-Tree([string]$namePattern, [int]$timeoutSeconds = 20) {
    $deadline = (Get-Date).AddSeconds($timeoutSeconds)
    $tree = ''
    while ((Get-Date) -lt $deadline) {
        $tree = Scroll-Tree $namePattern 6
        if ($tree -match $namePattern) { return $tree }
    }
    return (Read-Tree)
}
# Returns the tree once the pattern is in it, walking the page from its top one notch at a time and retrying until the
# timeout. Unlike the six-notch helper above, this reaches controls far down a one-column page at 125 %.
function Wait-ScrolledTree {
    param(
        [string]$Pattern,
        [int]$MaxNotches = 30,
        [int]$TimeoutSeconds = 20
    )
    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    do {
        $tree = Read-Tree
        if ($tree -match $Pattern) { return $tree }
        Scroll-Top
        for ($index = 0; $index -lt $MaxNotches; $index++) {
            $tree = Read-Tree
            if ($tree -match $Pattern) { return $tree }
            Scroll-Window 1
        }
    } while ((Get-Date) -lt $deadline)
    return (Read-Tree)
}
# Whether the pattern is in the tree, scrolling from the top up to the given number of notches without waiting: for a
# negative assertion (e.g. a deleted row is really gone) so a missing element does not wait out a timeout first.
function Test-ScrolledTree {
    param(
        [string]$Pattern,
        [int]$MaxNotches = 10
    )
    $tree = Read-Tree
    if ($tree -match $Pattern) { return $true }
    Scroll-Top
    for ($index = 0; $index -lt $MaxNotches; $index++) {
        $tree = Read-Tree
        if ($tree -match $Pattern) { return $true }
        Scroll-Window 1
    }
    return $false
}
# The only text control the preset dialog has: the page below it has no edit fields, so the first Edit is its name.
function Find-Edit {
    $all = $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
    foreach ($element in $all) {
        if ($element.Current.ControlType -eq [System.Windows.Automation.ControlType]::Edit) { return $element }
    }
    return $null
}
# Writes a value into the dialog's name field through UI Automation's value pattern. The scenario must not depend on
# the machine's keyboard layout or on its focus chain, so the text is a stored value the same way a slider's is. When
# the provider does not expose the value pattern, the dialog's own focus and a digits-only fallback are used.
function Set-Edit-Text([string]$value) {
    Ensure-Foreground
    $element = Find-Edit
    if ($null -eq $element) { return $false }
    $pattern = $null
    if ($element.TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern, [ref]$pattern)) {
        for ($attempt = 0; $attempt -lt 4; $attempt++) {
            try {
                $pattern.SetValue($value)
                Start-Sleep -Milliseconds 300
                if ($pattern.Current.Value -eq $value) { return $true }
            } catch { }
        }
    }
    try {
        $element.SetFocus()
        Start-Sleep -Milliseconds 300
    } catch { return $false }
    foreach ($character in $value.ToCharArray()) {
        $key = [int]$character
        if ($key -lt 0x30 -or $key -gt 0x39) { return $false }
        [PilotApp]::keybd_event([byte]$key, 0, 0, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 70
        [PilotApp]::keybd_event([byte]$key, 0, 2, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 180
    }
    return $true
}
# A band field's text, matched by the frequency the page shows under the chart (the slider's accessible name is the
# same frequency, and the field's name starts with it).
function Band-Field-Text([string]$frequency) {
    return (Field-Text $frequency)
}
function Wait-Band-Values([string[]]$frequencies, [double[]]$expected, [int]$timeoutSeconds = 20) {
    $deadline = (Get-Date).AddSeconds($timeoutSeconds)
    while ((Get-Date) -lt $deadline) {
        $matched = $true
        for ($index = 0; $index -lt $frequencies.Count; $index++) {
            $value = Parse-Value (Band-Field-Text $frequencies[$index])
            if ($null -eq $value -or [math]::Abs($value - $expected[$index]) -ge 0.01) { $matched = $false; break }
        }
        if ($matched) { return $true }
        Start-Sleep -Milliseconds 300
    }
    return $false
}
# The band fields after the pending-settle window. A value shown right after the request may still be the pending
# position; only a value the device confirmed is allowed to pass the check that calls this.
function Band-Values-After-Settle([string[]]$frequencies, [double[]]$expected) {
    Start-Sleep -Seconds 6
    $matched = $true
    for ($index = 0; $index -lt $frequencies.Count; $index++) {
        $value = Parse-Value (Band-Field-Text $frequencies[$index])
        if ($null -eq $value -or [math]::Abs($value - $expected[$index]) -ge 0.01) { $matched = $false }
    }
    return $matched
}
# Whether the saved-profile row with this name shows the applied mark: the row is an accessible button, so the mark
# is one of the row's own descendants. This does not depend on the order the store lists the rows in.
function Row-Shows-Mark([string]$rowNamePattern, [string]$mark) {
    $row = Find-Pattern-Element $rowNamePattern ([System.Windows.Automation.InvokePattern]::Pattern)
    if ($null -eq $row) { return $false }
    $all = $row.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
    foreach ($element in $all) {
        if ($element.Current.Name -eq $mark) { return $true }
    }
    return $false
}
# The language's words for the parts of the library this phase drives.
function New-Library-Words {
    $decimal = if ($Language -eq 'ru') { ',' } else { '.' }
    $hz = {
        param([string]$frequency, [bool]$kilo)
        if ($kilo) { if ($Language -eq 'ru') { "$frequency кГц" } else { "$frequency kHz" } }
        else { if ($Language -eq 'ru') { "$frequency Гц" } else { "$frequency Hz" } }
    }
    return @{
        importExport = if ($Language -eq 'ru') { 'Импорт и экспорт' } else { 'Import and export' }
        openFile = if ($Language -eq 'ru') { 'Открыть файл' } else { 'Open file' }
        paste = if ($Language -eq 'ru') { 'Вставить' } else { 'Paste' }
        saveToFile = if ($Language -eq 'ru') { 'Сохранить в файл' } else { 'Save to file' }
        importTitle = if ($Language -eq 'ru') { 'Импорт профилей' } else { 'Import profiles' }
        importNote = if ($Language -eq 'ru') { 'Импортировано 2 профиля' } else { 'Imported 2 profiles' }
        importButton = if ($Language -eq 'ru') { 'Импортировать 2 профиля' } else { 'Import 2 profiles' }
        importedLabel = if ($Language -eq 'ru') { 'Новый' } else { 'New' }
        savedNote = if ($Language -eq 'ru') { 'Сохранено в файл' } else { 'Saved to the file' }
        quickPresets = if ($Language -eq 'ru') { 'Быстрые пресеты' } else { 'Quick presets' }
        allPresets = if ($Language -eq 'ru') { 'Все пресеты' } else { 'All presets' }
        createPreset = if ($Language -eq 'ru') { 'Создать пресет' } else { 'Create preset' }
        create = if ($Language -eq 'ru') { 'Создать' } else { 'Create' }
        createDescription = if ($Language -eq 'ru') { 'Сохраним текущие настройки. Затем отметьте, какие из них применять.' } else { "We'll save the current settings. Then choose which of them to apply." }
        apply = if ($Language -eq 'ru') { 'Применить' } else { 'Apply' }
        applied = if ($Language -eq 'ru') { 'Применено' } else { 'Applied' }
        matches = if ($Language -eq 'ru') { 'Совпадает с текущими настройками' } else { 'Matches current settings' }
        bands = @(
            (& $hz '100' $false), (& $hz '200' $false), (& $hz '400' $false), (& $hz '800' $false),
            (& $hz ("1${decimal}6") $true), (& $hz ("3${decimal}2") $true),
            (& $hz ("6${decimal}4") $true), (& $hz ("12${decimal}8") $true))
        bandValues = @(1.6, -2.4, 3.0, 0.0, -1.5, 2.2, -3.8, 4.1)
        altBandValues = @(-3.0, 1.0, 2.0, 4.0, -1.0, 0.5, -2.5, 3.5)
    }
}

# The run's verdict, with the keyboard-focus failures separated from everything the app can control. A clean master
# binary fails the keyboard chain identically on a machine whose focus delivery is broken, so a run whose only
# failures are those checks is a blocked environment, not a passing build: it still exits 1. The checks file lists
# only checks, so the environment verdict goes to stderr and to its own blocker file; it is never a PASS and never
# adds a line to the checks. Both scenarios end through this one function.
function Complete-Run {
    $keyboardFocusFailures = @($failures | Where-Object { Is-Keyboard-Focus-Check $_ })
    $otherFailures = @($failures | Where-Object { -not (Is-Keyboard-Focus-Check $_) })
    $passed = $checks.Count - $failures.Count
    Write-Output "SUMMARY: PASS=$passed FAIL=$($failures.Count) KEYBOARD-FOCUS-FAIL=$($keyboardFocusFailures.Count) OTHER-FAIL=$($otherFailures.Count)"
    if ($keyboardFocusFailures.Count -gt 0 -and $otherFailures.Count -eq 0) {
        $blocker = "BLOCKED environment keyboard focus: $($keyboardFocusFailures.Count) Tab/focus checks did not receive the window's keyboard focus; a clean master binary fails them identically on this machine, so they are not a product result. All content checks passed."
        [Console]::Error.WriteLine($blocker)
        Set-Content -Path (Join-Path $OutDir (Evidence-Name 'blocker')) -Value (Scrub $blocker) -Encoding utf8
    }
}

# An exact accessible name as a regular expression, for the focus and state helpers.
function Name-Pattern([string]$name) {
    return '^' + [regex]::Escape($name) + '$'
}
# The expansion state a Select publishes: its own accessibility node reports expanded while its list is open, which
# is the state assistive technology reads without having to know whether the list is a child or its own window.
function Combo-Expanded([string]$namePattern) {
    $element = Find-Pattern-Element $namePattern ([System.Windows.Automation.ExpandCollapsePattern]::Pattern)
    if ($null -eq $element) { return $null }
    $pattern = $null
    if ($element.TryGetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern, [ref]$pattern)) {
        return $pattern.Current.ExpandCollapseState
    }
    return $null
}
# Whether the accessibility tree lists the given patterns in this order, each one after the previous (#358: the
# sidebar's SOUND and DEVICE groups are read from the tree's own order, not from a second expectation list).
function Sidebar-In-Order([string]$tree, [string[]]$patterns) {
    $previous = -1
    foreach ($pattern in $patterns) {
        $index = $tree.IndexOf($pattern)
        if ($index -lt 0 -or $index -le $previous) { return $false }
        $previous = $index
    }
    return $true
}
# The visible main window of one process. A phase that starts its own process finds its window by the process, never
# by the title of another run's window.
function Find-AppWindow([int]$processId) {
    $script:foundWindow = [IntPtr]::Zero
    $targetProcessId = $processId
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
# Waits for a phase's process to open its window and drives it at the logical size the keyboard checks need.
function Initialize-AppWindow([int]$processId) {
    $target = [IntPtr]::Zero
    for ($attempt = 0; $attempt -lt 120; $attempt++) {
        Start-Sleep -Milliseconds 250
        $started = Get-Process -Id $processId -ErrorAction SilentlyContinue
        if ($null -eq $started -or $started.HasExited) { throw 'the app exited before it opened its window' }
        $target = Find-AppWindow $processId
        if ($target -ne [IntPtr]::Zero) { break }
    }
    if ($target -eq [IntPtr]::Zero) { throw 'no window appeared' }
    Start-Sleep -Seconds 8
    $scale = [PilotApp]::GetDpiForWindow($target) / 96.0
    [PilotApp]::SetWindowPos($target, [IntPtr]::Zero, 20, 10, [int][Math]::Round(1280 * $scale) + 16, [int][Math]::Round(820 * $scale) + 40, 0x0040) | Out-Null
    Start-Sleep -Milliseconds 800
    if ([PilotApp]::GetForegroundWindow() -ne $target) {
        $currentThread = [PilotApp]::GetCurrentThreadId()
        $windowThread = 0
        [PilotApp]::GetWindowThreadProcessId($target, [ref]$windowThread) | Out-Null
        [PilotApp]::AttachThreadInput($currentThread, $windowThread, $true) | Out-Null
        [PilotApp]::SetForegroundWindow($target) | Out-Null
        [PilotApp]::AttachThreadInput($currentThread, $windowThread, $false) | Out-Null
    }
    Start-Sleep -Milliseconds 500
    return $target
}
# One Tab key press without the fixed settle `Press-Key` adds: a walk that reads the focused element after each step
# cannot wait a second per step.
function Press-Tab([int]$times = 1) {
    Ensure-Foreground
    for ($index = 0; $index -lt $times; $index++) {
        [PilotApp]::keybd_event(0x09, 0, 0, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 60
        [PilotApp]::keybd_event(0x09, 0, 2, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 140
    }
}
# Tabs until the focused element's accessible name matches, logging each step: the evidence then shows the chain the
# window actually presents instead of a count that the page's own new controls would invalidate.
function Tab-Until([string]$namePattern, [int]$maxTabs = 40) {
    for ($index = 0; $index -lt $maxTabs; $index++) {
        Press-Tab
        $focused = Focused-Element
        $name = if ($null -ne $focused) { $focused.Current.Name } else { '<none>' }
        $log.Add("tab focus: $name")
        if ($name -match $namePattern) { return $true }
    }
    return $false
}

# The segmented choices' keyboard focus ring as the accessibility tree reports it (#354). A choice publishes one
# group and one rectangle per option; the focused option's rectangle is one option inside the group, and Tab moves
# the focus to the next option's rectangle, which is the rectangle the headless test pins the ring to. The ring's own
# extent is not in the accessibility tree, so this measures the geometry the ring is drawn from and the screenshot
# shows the drawn ring around that option.
function Assert-SegmentedRingGeometry {
    param(
        [string]$Title,
        [string[]]$Options,
        [string]$Case,
        [double]$Dpi,
        [string]$Screenshot = ''
    )
    $group = Find-Group $Title
    $elements = @($Options | ForEach-Object { Find-Pattern-Element (Name-Pattern $_) ([System.Windows.Automation.TogglePattern]::Pattern) })
    $missing = @($elements | Where-Object { $null -eq $_ }).Count
    Check "the $Title choice publishes one group of separate options $Case" (($null -ne $group) -and ($missing -eq 0))
    if ($null -eq $group -or $missing -gt 0) { return }
    $groupRect = Logical-Rect $group $Dpi
    $optionRects = @($elements | ForEach-Object { Logical-Rect $_ $Dpi })
    $insideCount = @($optionRects | Where-Object { Test-Rect-Contains $groupRect $_ }).Count
    $narrowCount = @($optionRects | Where-Object { $_.Width -lt ($groupRect.Width - 8) }).Count
    $overlap = $false
    for ($index = 0; $index -lt $optionRects.Count - 1; $index++) {
        if ($optionRects[$index].Right -gt ($optionRects[$index + 1].Left + 2)) { $overlap = $true }
    }
    Check "the $Title options are separate rectangles inside their group $Case" (
        ($insideCount -eq $optionRects.Count) -and ($narrowCount -eq $optionRects.Count) -and (-not $overlap))
    # A page republish can drop the focus a moment after it is set, so a focus step re-anchors and retries instead of
    # trusting one key.
    $focused = $null
    $focusedRect = $null
    for ($attempt = 0; $attempt -lt 3; $attempt++) {
        if (-not (Focus-Named (Name-Pattern $Options[0]))) { continue }
        Start-Sleep -Milliseconds 250
        $candidate = Focused-Element
        if ($null -ne $candidate -and $candidate.Current.Name -eq $Options[0]) {
            $focused = $candidate
            $focusedRect = Logical-Rect $candidate $Dpi
            break
        }
    }
    Check "Focus reaches the first $Title option $Case" ($null -ne $focused)
    Check "the focused $Title option is one option inside its group $Case" (
        ($null -ne $focusedRect) -and (Test-Rect-Contains $groupRect $focusedRect) -and
        ($focusedRect.Width -lt ($groupRect.Width - 8)))
    $nextRect = $null
    for ($attempt = 0; $attempt -lt 3; $attempt++) {
        $null = Focus-Named (Name-Pattern $Options[0])
        Press-Tab
        Start-Sleep -Milliseconds 250
        $candidate = Focused-Element
        if ($null -ne $candidate -and $candidate.Current.Name -eq $Options[1]) {
            $nextRect = Logical-Rect $candidate $Dpi
            break
        }
    }
    Check "Tab moves the focus ring to the next $Title option $Case" (
        ($null -ne $nextRect) -and (Test-Rect-Contains $groupRect $nextRect) -and
        ([Math]::Abs($nextRect.Left - $optionRects[1].Left) -le 2))
    if ($Screenshot -ne '' -and $null -ne $nextRect) {
        Save-Screenshot $Screenshot $handle
    }
}

# The shared destructive confirmation (#312): the words the page passes in, the 520 px card, and the Cancel -> action
# chain. The card's background is not an accessibility node, so its rectangle is reconstructed from the dialog's own
# layout: DialogFrame pads the title by 26 px at the top-left and the bottom-aligned action by 26 px at the right and
# bottom. The real UIA rectangles of the five controls must agree with that 520 px centered card and stay inside the
# window. The keyboard checks use the focused element's own rectangle: the Button component draws its focus ring
# around the button's cell, so a ring on the card or a group would show up as a wider focused rectangle.
function Assert-ConfirmDialogLayout {
    param(
        [string]$Dialog,
        [string]$Title,
        [string]$Description,
        [string]$Action,
        [string]$Case = '',
        [string]$FocusScreenshot = ''
    )
    $russian = $Language -eq 'ru'
    $close = if ($russian) { 'Закрыть' } else { 'Close' }
    $cancel = if ($russian) { 'Отменить' } else { 'Cancel' }
    $dpi = [PilotApp]::GetDpiForWindow($handle) / 96.0

    $tree = Read-Tree
    $titleAt = $tree.IndexOf("Text name='$Title'")
    $closeAt = $tree.IndexOf("Button name='$close'")
    $descriptionAt = $tree.IndexOf("Text name='$Description'")
    $cancelAt = $tree.IndexOf("Button name='$cancel'")
    $actionAt = $tree.IndexOf("Button name='$Action'")
    Check "the $Dialog confirmation publishes its title, Close, description, Cancel and $Action in tree order$Case" (
        ($titleAt -ge 0) -and ($closeAt -gt $titleAt) -and ($descriptionAt -gt $closeAt) -and
        ($cancelAt -gt $descriptionAt) -and ($actionAt -gt $cancelAt))

    $titleElement = Find-Control $Title ([System.Windows.Automation.ControlType]::Text)
    $descriptionElement = Find-Control $Description ([System.Windows.Automation.ControlType]::Text)
    $closeElement = Find-Control $close ([System.Windows.Automation.ControlType]::Button)
    $cancelElement = Find-Control $cancel ([System.Windows.Automation.ControlType]::Button)
    $actionElement = Find-Control $Action ([System.Windows.Automation.ControlType]::Button)
    $missing = @()
    if ($null -eq $titleElement) { $missing += 'title' }
    if ($null -eq $descriptionElement) { $missing += 'description' }
    if ($null -eq $closeElement) { $missing += 'Close' }
    if ($null -eq $cancelElement) { $missing += 'Cancel' }
    if ($null -eq $actionElement) { $missing += $Action }
    Check "the $Dialog confirmation exposes its five controls with their roles and labels$Case (missing: $($missing -join ', '))" ($missing.Count -eq 0)
    if ($missing.Count -gt 0) { return }

    $windowBounds = Window-Rectangle
    $windowLeft = $windowBounds.Left / $dpi
    $windowTop = $windowBounds.Top / $dpi
    $windowRight = $windowBounds.Right / $dpi
    $windowBottom = $windowBounds.Bottom / $dpi
    $titleRect = Logical-Rect $titleElement $dpi
    $descriptionRect = Logical-Rect $descriptionElement $dpi
    $closeRect = Logical-Rect $closeElement $dpi
    $cancelRect = Logical-Rect $cancelElement $dpi
    $actionRect = Logical-Rect $actionElement $dpi
    $card = [pscustomobject]@{
        Left = $titleRect.Left - 26
        Top = $titleRect.Top - 26
        Right = $actionRect.Right + 26
        Bottom = $actionRect.Bottom + 26
        Width = ($actionRect.Right + 26) - ($titleRect.Left - 26)
        Height = ($actionRect.Bottom + 26) - ($titleRect.Top - 26)
    }
    $cardCentre = ($card.Left + $card.Right) / 2
    $windowCentre = ($windowLeft + $windowRight) / 2
    Check "the $Dialog confirmation draws the 520 px card centred in the window$Case (width $([Math]::Round($card.Width)) px, centre offset $([Math]::Round($cardCentre - $windowCentre)) px)" (
        ([Math]::Abs($card.Width - 520) -le 2) -and ([Math]::Abs($cardCentre - $windowCentre) -le 2))
    Check "the $Dialog confirmation keeps its card inside the window$Case (card $([Math]::Round($card.Left))..$([Math]::Round($card.Right)) x $([Math]::Round($card.Top))..$([Math]::Round($card.Bottom)), window $([Math]::Round($windowLeft))..$([Math]::Round($windowRight)) x $([Math]::Round($windowTop))..$([Math]::Round($windowBottom)))" (
        ($card.Left -ge $windowLeft - 1) -and ($card.Right -le $windowRight + 1) -and
        ($card.Top -ge $windowTop - 1) -and ($card.Bottom -le $windowBottom + 1))

    $controls = @($titleRect, $descriptionRect, $closeRect, $cancelRect, $actionRect)
    $outside = @()
    foreach ($control in $controls) {
        if (-not (Test-Rect-Contains $card $control)) { $outside += "$([Math]::Round($control.Left))..$([Math]::Round($control.Right)) x $([Math]::Round($control.Top))..$([Math]::Round($control.Bottom))" }
    }
    $offscreen = @(@($titleElement, $descriptionElement, $closeElement, $cancelElement, $actionElement) | Where-Object { $_.Current.IsOffscreen }).Count
    Check "the $Dialog confirmation draws its title, description and buttons inside the card$Case (outside: $($outside -join '; '))" (($outside.Count -eq 0) -and ($offscreen -eq 0))
    Check "the $Dialog confirmation keeps Cancel left of $Action and both inside the card$Case" (
        ($cancelRect.Left -lt $actionRect.Left) -and ($cancelRect.Right -le $actionRect.Left - 2) -and
        (Test-Rect-Contains $card $cancelRect) -and (Test-Rect-Contains $card $actionRect))

    $cancelFocused = Focus-Named (Name-Pattern $cancel)
    $focused = Focused-Element
    $focusedRect = if ($null -eq $focused) { $null } else { Logical-Rect $focused $dpi }
    Check "Cancel can be focused with the keyboard$Case" ($cancelFocused -and ($null -ne $focused) -and ($focused.Current.Name -eq $cancel))
    Check "the focused Cancel is the button's own rectangle, not the card's$Case" (
        ($null -ne $focusedRect) -and ($focusedRect.Width -lt ($card.Width / 2)) -and
        ([Math]::Abs($focusedRect.Left - $cancelRect.Left) -le 2) -and ([Math]::Abs($focusedRect.Top - $cancelRect.Top) -le 2) -and
        ([Math]::Abs($focusedRect.Width - $cancelRect.Width) -le 2) -and ([Math]::Abs($focusedRect.Height - $cancelRect.Height) -le 2))

    Press-Tab
    Start-Sleep -Milliseconds 250
    $afterTab = Focused-Element
    $afterTabRect = if ($null -eq $afterTab) { $null } else { Logical-Rect $afterTab $dpi }
    Check "Tab moves from Cancel to $Action in the $Dialog confirmation$Case" (
        ($null -ne $afterTab) -and ($afterTab.Current.Name -eq $Action))
    Check "the focused $Action is the button's own rectangle, not the card's$Case" (
        ($null -ne $afterTabRect) -and ($afterTabRect.Width -lt ($card.Width / 2)) -and
        ([Math]::Abs($afterTabRect.Left - $actionRect.Left) -le 2) -and ([Math]::Abs($afterTabRect.Top - $actionRect.Top) -le 2) -and
        ([Math]::Abs($afterTabRect.Width - $actionRect.Width) -le 2) -and ([Math]::Abs($afterTabRect.Height - $actionRect.Height) -le 2) -and
        (Test-Rect-Contains $card $afterTabRect))
    if ($FocusScreenshot -ne '') { Save-Screenshot $FocusScreenshot $handle }
}

# Writes a value into a named edit control through UI Automation's value pattern, e.g. the Save-profile dialog's Name
# field on the Equalizer page, where the band fields are edits too and the first edit is not the dialog's field.
function Set-Edit-Named-Text([string]$namePattern, [string]$value) {
    Ensure-Foreground
    $element = Find-Edit-Named $namePattern
    if ($null -eq $element) { return $false }
    $pattern = $null
    if ($element.TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern, [ref]$pattern)) {
        for ($attempt = 0; $attempt -lt 4; $attempt++) {
            try {
                $pattern.SetValue($value)
                Start-Sleep -Milliseconds 300
                if ($pattern.Current.Value -eq $value) { return $true }
            } catch { }
        }
    }
    return $false
}

# Opens the destructive confirmation that hangs off a saved profile's or preset card's own "more" menu: scroll its
# menu button into the tree, open the menu, invoke its Delete item, and wait for the shared confirmation's title.
function Open-ConfirmDeleteDialog {
    param(
        [string]$MoreLabel,
        [string]$DeleteLabel,
        [string]$Title,
        [string]$Description = '',
        [int]$MaxNotches = 36
    )
    $null = Wait-ScrolledTree ([regex]::Escape($MoreLabel)) $MaxNotches 15
    if (-not (Invoke-Named "^$([regex]::Escape($MoreLabel))$")) { return $false }
    $menuPattern = "Button name='" + [regex]::Escape($DeleteLabel) + "'"
    $menuTree = Wait-Tree $menuPattern 10
    if (-not ($menuTree -match $menuPattern)) { return $false }
    if (-not (Invoke-Named "^$([regex]::Escape($DeleteLabel))$")) { return $false }
    $titlePattern = [regex]::Escape($Title)
    $descriptionPattern = if ($Description -ne '') { [regex]::Escape($Description) } else { '' }
    $dialog = Wait-Tree-Confirmed -Condition {
        param($tree)
        ($tree -match $titlePattern) -and ($descriptionPattern -eq '' -or ($tree -match $descriptionPattern))
    } -TimeoutSeconds 15
    return $dialog.Confirmed
}

# The default launch navigates to each page through its real sidebar, including after a restart.
function Open-ReleasePage([string]$Name) {
    $null = Wait-Tree ([regex]::Escape("TabItem name='$Name'")) 30
    Check "the default window can focus $Name" (Focus-Named (Name-Pattern $Name))
    Press-Key 0x20
}

# Check the state the shared controls publish to assistive
# technology, and that Tab reaches the shared Segmented, Swatch, Toggle and CheckRow controls with Space acting on
# them, then starts the window once more on a device page and checks that its settings-row Toggle joins the chain, and
# once more on the Sound mode page to check the shared section page's aside (#355).
function Invoke-ReleaseWindowScenario {
    $appearance = if ($Language -eq 'ru') { 'Внешний вид' } else { 'Appearance' }
    $settingsName = if ($Language -eq 'ru') { 'Настройки' } else { 'Settings' }
    $followSystem = if ($Language -eq 'ru') { 'Как в системе' } else { 'Follow system' }
    $lightName = if ($Language -eq 'ru') { 'Светлая' } else { 'Light' }
    $darkName = if ($Language -eq 'ru') { 'Тёмная' } else { 'Dark' }
    $purpleName = if ($Language -eq 'ru') { 'Фиолетовая' } else { 'Purple' }
    $sageName = if ($Language -eq 'ru') { 'Шалфей' } else { 'Sage' }
    $roseName = if ($Language -eq 'ru') { 'Розовая' } else { 'Rose' }
    $silverName = if ($Language -eq 'ru') { 'Серебристый' } else { 'Silver' }
    $tilesName = if ($Language -eq 'ru') { 'Плитки' } else { 'Tiles' }
    $badgeTitle = if ($Language -eq 'ru') { 'Значок одного наушника' } else { 'One earbud badge' }
    # The three Segmented rows the focus-ring phase drives (#354), by the labels the window draws.
    $themeTitle = if ($Language -eq 'ru') { 'Тема' } else { 'Theme' }
    $contentScaleTitle = if ($Language -eq 'ru') { 'Масштаб содержимого' } else { 'Content scale' }
    $deviceColorTitle = if ($Language -eq 'ru') { 'Цвет устройства на рисунках' } else { 'Device color in pictures' }
    $asThemeName = if ($Language -eq 'ru') { 'Как тема' } else { 'As the theme' }
    $blackName = if ($Language -eq 'ru') { 'Чёрный' } else { 'Black' }
    $languageTitle = if ($Language -eq 'ru') { 'Язык приложения' } else { 'App language' }
    $notificationTitle = if ($Language -eq 'ru') { 'Значок в области уведомлений' } else { 'Notification area icon' }
    $closeTrayTitle = if ($Language -eq 'ru') { 'Закрывать в область уведомлений' } else { 'Close to notification area' }
    $batteryItem = if ($Language -eq 'ru') { 'Заряд' } else { 'Battery' }
    $modesItem = if ($Language -eq 'ru') { 'Режим звука' } else { 'Sound mode' }
    $airplaneItem = if ($Language -eq 'ru') { 'Режим полёта' } else { 'Airplane Mode' }
    $presetsItem = if ($Language -eq 'ru') { 'Быстрые пресеты' } else { 'Quick presets' }
    $copyLogs = if ($Language -eq 'ru') { 'Скопировать логи' } else { 'Copy logs' }
    $openDiagnostics = if ($Language -eq 'ru') { 'Открыть диагностику' } else { 'Open diagnostics' }
    $diagnosticsTitle = if ($Language -eq 'ru') { 'Диагностика' } else { 'Diagnostics' }
    # The language rows are the languages' own names, so they are the same in either window language. The Select's
    # arrow keys choose the neighbour of the current language in that same list.
    $englishName = 'English'
    $russianName = 'Русский'
    $ownLanguageCode = if ($Language -eq 'ru') { 'ru' } else { 'en' }
    $nextLanguageCode = if ($Language -eq 'ru') { 'tr' } else { 'arz' }
    $settingsConfig = Join-Path $configDirectory 'openscl4-config.toml'
    $releaseProcess = $process

    # Check the default entry through the modular window.
    Open-ReleasePage $settingsName
    $tree = Wait-Tree ([regex]::Escape($appearance)) 30
    $null = Dump-Tree 'Release window: Settings page'
    Save-Screenshot 'release-settings'
    Check 'the release window opens the Settings page of the demo device' ($tree -match [regex]::Escape($appearance))
    # The tray-item rows continue below the first viewport. Read the whole Settings page, from Appearance to the
    # Quit button beneath the rows, so an LDAC row cannot pass just by being off screen (#442 review).
    $null = Wait-Tree ([regex]::Escape($trayTitle)) 10
    $releaseSettingsScan = Read-FullPageTree -TopPattern ([regex]::Escape($appearance)) -BottomPattern ([regex]::Escape($quitLabel))
    Check 'the release Settings page scrolls from Appearance to the tray Quit button' ($releaseSettingsScan.Complete)
    Check 'the Windows tray settings offer battery, sound modes, the optional airplane mode and presets without LDAC' (
        ($releaseSettingsScan.Tree -match "CheckBox name='$batteryItem'") -and
        ($releaseSettingsScan.Tree -match "CheckBox name='$modesItem'") -and
        ($releaseSettingsScan.Tree -match "CheckBox name='$airplaneItem'") -and
        ($releaseSettingsScan.Tree -match "CheckBox name='$presetsItem'") -and
        -not ($releaseSettingsScan.Tree -match "CheckBox name='LDAC'"))
    # The full-page scan leaves the page at its lower end; the keyboard chain below starts again from the top.
    Scroll-Top
    $null = Wait-Tree ([regex]::Escape($appearance)) 10
    Check 'the default Settings page links to modular diagnostics' (
        ($releaseSettingsScan.Tree -match [regex]::Escape($openDiagnostics)) -and
        -not ($releaseSettingsScan.Tree -match [regex]::Escape("Button name='$copyLogs'")))
    Check 'the default window offers the modular diagnostics page' ($tree -match [regex]::Escape("TabItem name='$diagnosticsTitle'"))
    Check 'the demo device gives the page its device-dependent controls' (
        ($tree -match [regex]::Escape($badgeTitle)) -and ($tree -match [regex]::Escape($tilesName)))

    # The shared controls publish the state they draw; the two choice groups read as one list each.
    Check 'the theme choices publish which option is selected' ((@(Toggle-States @($followSystem, $lightName, $darkName)) -join ',') -eq 'On,Off,Off')
    Check 'the accent swatches publish which palette is selected' ((@(Toggle-States @($purpleName, $sageName, $roseName)) -join ',') -eq 'On,Off,Off')
    Check 'the one-earbud badge Toggle publishes its checked state' ((Toggle-State (Name-Pattern $badgeTitle)) -eq 'On')
    Check 'the tray item CheckRow publishes its checked state' ((Toggle-State (Name-Pattern $batteryItem)) -eq 'On')
    $themeOption = Find-Pattern-Element (Name-Pattern $followSystem) ([System.Windows.Automation.TogglePattern]::Pattern)
    Check 'the Segmented option is enabled and keyboard focusable in the accessibility tree' (
        ($null -ne $themeOption) -and $themeOption.Current.IsEnabled -and $themeOption.Current.IsKeyboardFocusable)
    $swatch = Find-Pattern-Element (Name-Pattern $roseName) ([System.Windows.Automation.TogglePattern]::Pattern)
    Check 'the Swatch is enabled and keyboard focusable in the accessibility tree' (
        ($null -ne $swatch) -and $swatch.Current.IsEnabled -and $swatch.Current.IsKeyboardFocusable)
    $checkRow = Find-Pattern-Element (Name-Pattern $batteryItem) ([System.Windows.Automation.TogglePattern]::Pattern)
    Check 'the CheckRow is enabled and keyboard focusable in the accessibility tree' (
        ($null -ne $checkRow) -and $checkRow.Current.IsEnabled -and $checkRow.Current.IsKeyboardFocusable)

    # --- the Settings page's keyboard chain ---
    Check 'the Settings entry can be focused with the keyboard' (Focus-Named (Name-Pattern $settingsName))
    Press-Key 0x20
    Start-Sleep -Seconds 1
    Check 'Tab from the sidebar reaches the Theme choice' (Tab-Until (Name-Pattern $followSystem) 8)
    Save-Screenshot 'release-settings-theme-focus'
    Check 'Tab reaches the next theme option' (Tab-Until (Name-Pattern $lightName) 4)
    Press-Key 0x20
    Check 'Space on a Theme option saves the light theme' (Wait-Config 'theme = "light"')
    Check 'Tab reaches the next theme option again' (Tab-Until (Name-Pattern $darkName) 3)
    Press-Key 0x0D
    Check 'Enter on the next Theme option saves the dark theme' (Wait-Config 'theme = "dark"')
    # A Segmented option handles Space itself and leaves the arrow keys and Escape alone: they save no choice.
    $configBeforeArrows = Get-Content -LiteralPath $settingsConfig -Raw
    Press-Key 0x27
    Press-Key 0x1B
    Start-Sleep -Milliseconds 500
    Check 'the Segmented choice does not change on the arrow keys or Escape' (
        (Get-Content -LiteralPath $settingsConfig -Raw) -eq $configBeforeArrows)
    # Re-anchor the focus on the page: the arrow keys may have moved it with Slint's own navigation, and the next
    # walk checks the page's chain, not where that navigation left off.
    $null = Focus-Named (Name-Pattern $darkName)
    Check 'Tab reaches a Content scale option' (Tab-Until '^(100%|110%|125%)$' 8)
    Check 'Tab reaches the 125% content scale option' (Tab-Until '^125%$' 4)
    Press-Key 0x20
    Check 'Space on a Content scale option saves 125%' (Wait-Config 'contentScale = "125"')
    # #341 folds the Settings page into one column at the 125 % content scale the walk just chose, and the layout swap
    # drops the keyboard focus Space left on the option; the next Tab sequence would start at the sidebar instead of
    # the page. Re-anchor the walk on the page's visible Theme choice, as the arrow-key step above does, so the chain
    # below is the folded page's own.
    $null = Focus-Named (Name-Pattern $darkName)
    Check 'Tab reaches an accent Swatch' (Tab-Until (Name-Pattern $roseName) 8)
    Save-Screenshot 'release-settings-swatch-focus'
    Press-Key 0x20
    Check 'Space on an accent Swatch saves the accent' (Wait-Config 'accent = "rose"')
    Check 'Tab reaches a device-picture Segmented option' (Tab-Until (Name-Pattern $silverName) 8)
    Check 'Tab reaches a Sound modes Segmented option' (Tab-Until (Name-Pattern $tilesName) 8)
    Press-Key 0x20
    Check 'Space on a Sound modes option saves the choice' (Wait-Config 'soundModeView = "tiles"')
    Check 'Tab reaches the one-earbud badge Toggle' (Tab-Until (Name-Pattern $badgeTitle) 8)
    Save-Screenshot 'release-settings-toggle-focus'
    Press-Key 0x0D
    Check 'Enter on the one-earbud badge Toggle saves it' (Wait-Config 'oneEarbudBadge = false')
    Check 'the badge Toggle publishes the changed checked state' ((Toggle-State (Name-Pattern $badgeTitle)) -eq 'Off')

    # --- the app language Select: Space opens its list, Escape closes it, arrows choose and restore ---
    Check 'Tab reaches the app language Select' (Tab-Until (Name-Pattern $languageTitle) 8)
    $languageFocused = Focused-Element
    Check 'the app language Select is published as a combo box' (
        ($null -ne $languageFocused) -and $languageFocused.Current.ControlType -eq [System.Windows.Automation.ControlType]::ComboBox)
    $configBeforePopup = Get-Content -LiteralPath $settingsConfig -Raw
    $collapsed = [System.Windows.Automation.ExpandCollapseState]::Collapsed
    $expanded = [System.Windows.Automation.ExpandCollapseState]::Expanded
    Check 'the app language Select is published as collapsed' ((Combo-Expanded (Name-Pattern $languageTitle)) -eq $collapsed)
    Press-Key 0x20
    Start-Sleep -Seconds 1
    # Slint adds the pop-up's items to the main window's accessibility tree, so the list is read from the same tree
    # the rest of the page is; the capture is of the main window, because the list is a child window of it.
    Check 'Space opens the app language list' ((Combo-Expanded (Name-Pattern $languageTitle)) -eq $expanded)
    $listTree = Read-Tree
    $ownLanguageName = if ($Language -eq 'ru') { $russianName } else { $englishName }
    Check 'the app language list announces its rows' ($listTree -match [regex]::Escape("Button name='$ownLanguageName'"))
    Check 'the app language list announces the selected language' ((Toggle-State (Name-Pattern $ownLanguageName)) -eq 'On')
    Save-Screenshot 'release-settings-language-list'
    Press-Key 0x1B
    Start-Sleep -Seconds 1
    Check 'Escape closes the app language list' ((Combo-Expanded (Name-Pattern $languageTitle)) -eq $collapsed)
    Check 'Escape leaves the app language unchanged' ((Get-Content -LiteralPath $settingsConfig -Raw) -eq $configBeforePopup)
    Press-Key 0x28
    Check 'ArrowDown in the app language Select saves the next language' (Wait-Config "language = `"$nextLanguageCode`"")
    Press-Key 0x26
    Check 'ArrowUp restores the saved app language' (Wait-Config "language = `"$ownLanguageCode`"")

    # --- the tray Toggle and the tray item CheckRows on the same page ---
    Check 'Tab reaches the notification area Toggle' (Tab-Until (Name-Pattern $notificationTitle) 10)
    Check 'the notification area Toggle is enabled in the accessibility tree' (
        $null -ne (Find-Pattern-Element (Name-Pattern $notificationTitle) ([System.Windows.Automation.TogglePattern]::Pattern)))
    Check 'Tab reaches a tray item CheckRow' (Tab-Until (Name-Pattern $batteryItem) 6)
    Save-Screenshot 'release-settings-checkrow-focus'
    Press-Key 0x20
    Check 'Space on a tray item CheckRow saves the unchecked state' (Wait-Config 'battery = false')
    Check 'the CheckRow publishes the changed checked state' ((Toggle-State (Name-Pattern $batteryItem)) -eq 'Off')
    Press-Key 0x20
    Check 'Space on the tray item CheckRow saves the checked state again' (Wait-Config 'battery = true')
    Check 'Tab reaches the modes CheckRow' (Tab-Until (Name-Pattern $modesItem) 3)
    Check 'Tab reaches the Airplane Mode CheckRow' (Tab-Until (Name-Pattern $airplaneItem) 3)
    Save-Screenshot 'release-settings-airplane-focus'
    Press-Key 0x20
    Check 'Space on the Airplane Mode CheckRow saves the unchecked state' (Wait-Config 'airplaneMode = false')
    Check 'the Airplane Mode CheckRow publishes the changed checked state' ((Toggle-State (Name-Pattern $airplaneItem)) -eq 'Off')
    Press-Key 0x20
    Check 'Space on the Airplane Mode CheckRow saves the checked state again' (Wait-Config 'airplaneMode = true')
    Check 'the Airplane Mode CheckRow publishes the checked state again' ((Toggle-State (Name-Pattern $airplaneItem)) -eq 'On')
    Check 'Tab reaches the quick-presets CheckRow' (Tab-Until (Name-Pattern $presetsItem) 4)
    Press-Key 0x20
    Check 'Space on the quick-presets CheckRow saves the unchecked state' (Wait-Config 'presets = false')
    Check 'Tab reaches the close-to-notification-area Toggle' (Tab-Until (Name-Pattern $closeTrayTitle) 4)
    Check 'the close-to-notification-area Toggle is enabled in the accessibility tree' (
        $null -ne (Find-Pattern-Element (Name-Pattern $closeTrayTitle) ([System.Windows.Automation.TogglePattern]::Pattern)))

    # --- #358: the release window's SOUND and DEVICE layout is the same canon the pilot publishes ---
    $releaseSoundGroup = if ($Language -eq 'ru') { 'ЗВУК' } else { 'SOUND' }
    $releaseDeviceGroup = if ($Language -eq 'ru') { 'УСТРОЙСТВО' } else { 'DEVICE' }
    $releaseSoundModeName = if ($Language -eq 'ru') { 'Режим звука' } else { 'Sound mode' }
    $releaseEqName = if ($Language -eq 'ru') { 'Эквалайзер' } else { 'Equalizer' }
    $releaseEffectsName = if ($Language -eq 'ru') { 'Звук и эффекты' } else { 'Sound and effects' }
    $releasePresetsName = if ($Language -eq 'ru') { 'Быстрые пресеты' } else { 'Quick presets' }
    $releaseControlsName = if ($Language -eq 'ru') { 'Управление' } else { 'Controls' }
    $releaseComfortName = if ($Language -eq 'ru') { 'Комфорт' } else { 'Comfort' }
    $releasePowerName = if ($Language -eq 'ru') { 'Питание и подсказки' } else { 'Power and prompts' }
    $releaseConnectionsName = if ($Language -eq 'ru') { 'Подключения' } else { 'Connections' }
    $releaseCaseName = if ($Language -eq 'ru') { 'Кейс' } else { 'Case' }
    $releaseAboutName = if ($Language -eq 'ru') { 'Об устройстве' } else { 'About the device' }
    $releaseSidebarTree = Read-Tree
    Check 'the release window groups Sound mode, Equalizer, Sound and effects and Quick presets under SOUND (#358)' (
        Sidebar-In-Order $releaseSidebarTree @(
            "Text name='$releaseSoundGroup'",
            "TabItem name='$releaseSoundModeName'",
            "TabItem name='$releaseEqName'",
            "TabItem name='$releaseEffectsName'",
            "TabItem name='$releasePresetsName'",
            "Text name='$releaseDeviceGroup'"
        ))
    Check 'the release window groups Controls, Comfort, Power and prompts, Connections, Case and About under DEVICE (#358)' (
        Sidebar-In-Order $releaseSidebarTree @(
            "Text name='$releaseDeviceGroup'",
            "TabItem name='$releaseControlsName'",
            "TabItem name='$releaseComfortName'",
            "TabItem name='$releasePowerName'",
            "TabItem name='$releaseConnectionsName'",
            "TabItem name='$releaseCaseName'",
            "TabItem name='$releaseAboutName'"
        ))
    Check 'the release window sidebar offers Sound and effects in SOUND' (Focus-Named "^$([regex]::Escape($releaseEffectsName))$")
    Press-Key 0x20
    $releaseEffectsTree = Wait-Tree 'LDAC' 20
    Check 'the release window opens Sound and effects from SOUND (#358)' (
        ($releaseEffectsTree -match [regex]::Escape($releaseEffectsName)) -and ($releaseEffectsTree -match 'LDAC'))
    Save-Screenshot 'release-effects'
    $releaseCreatePreset = if ($Language -eq 'ru') { 'Создать пресет' } else { 'Create preset' }
    Check 'the release window sidebar offers Quick presets in SOUND' (Focus-Named "^$([regex]::Escape($releasePresetsName))$")
    Press-Key 0x20
    $releasePresetsTree = Wait-Tree ([regex]::Escape($releaseCreatePreset)) 20
    Check 'the release window opens Quick presets from SOUND (#358)' (
        ($releasePresetsTree -match [regex]::Escape($releasePresetsName)) -and ($releasePresetsTree -match [regex]::Escape($releaseCreatePreset)))
    Save-Screenshot 'release-quick-presets'

    if ($ReleaseSettingsOnly) { return }

    # --- a device page: the shared Toggle in a settings row of the Comfort page ---
    if ($null -ne $releaseProcess -and -not $releaseProcess.HasExited) {
        $releaseProcess.Kill()
        $releaseProcess.WaitForExit(5000) | Out-Null
    }
    # The killed process releases the configuration's single-instance claim; give the next start a moment to take it.
    Start-Sleep -Seconds 1

    # --- the shared destructive confirmations (#312) on the release entry, in the audit's window/theme/scale matrix ---
    # Both window entries render the same AppWindow. The release entry starts with its debug demo Liberty 4 Pro as a
    # saved catalog record: My devices offers Forget, the Equalizer page's own Save profile dialog creates a profile
    # and Quick presets' Create preset dialog creates a preset (the editor then closes with Done). Each
    # fresh process drives the three destructive confirmations: their title/description/buttons, the 520 px card,
    # Close and Cancel paths, focus and Tab order, Space/Enter and the page effect. The first run per language is the
    # functional 1280 x 820 / 100 % / light pass; the rest are the 800 x 600 matrix at 100/110/125 % in both themes
    # (Russian, the longest text) and the English 800 x 600 / 125 % wrap control.
    $confirmClose = if ($Language -eq 'ru') { 'Закрыть' } else { 'Close' }
    $confirmCancel = if ($Language -eq 'ru') { 'Отменить' } else { 'Cancel' }
    $confirmDelete = if ($Language -eq 'ru') { 'Удалить' } else { 'Delete' }
    $confirmForgetAction = if ($Language -eq 'ru') { 'Забыть' } else { 'Forget' }
    $confirmForgetDevice = if ($Language -eq 'ru') { 'Забыть устройство' } else { 'Forget device' }
    $confirmSaveProfile = if ($Language -eq 'ru') { 'Сохранить профиль' } else { 'Save profile' }
    $confirmSave = if ($Language -eq 'ru') { 'Сохранить' } else { 'Save' }
    $confirmName = if ($Language -eq 'ru') { 'Название' } else { 'Name' }
    $confirmCreatePreset = if ($Language -eq 'ru') { 'Создать пресет' } else { 'Create preset' }
    $confirmCreate = if ($Language -eq 'ru') { 'Создать' } else { 'Create' }
    $confirmProfilesHeading = if ($Language -eq 'ru') { 'Мои профили' } else { 'My profiles' }
    $confirmSaveProfileDescription = if ($Language -eq 'ru') { 'Сохраните текущие значения эквалайзера устройства для повторного использования.' } else { 'Save the current device equalizer values as a reusable profile.' }
    $confirmProfileName = '312 profile'
    $confirmPresetName = '312 preset'
    $confirmMoreProfile = if ($Language -eq 'ru') { "Ещё для «$confirmProfileName»" } else { "More for `u{201C}$confirmProfileName`u{201D}" }
    $confirmMorePreset = if ($Language -eq 'ru') { "Действия с пресетом «$confirmPresetName»" } else { "More actions for $confirmPresetName" }
    $confirmProfileDeleteTitle = if ($Language -eq 'ru') { 'Удалить профиль эквалайзера?' } else { 'Delete equalizer profile?' }
    $confirmProfileDeleteDescription = if ($Language -eq 'ru') { "Вы уверены, что хотите удалить «$confirmProfileName»?" } else { "Are you sure you want to delete `u{201C}$confirmProfileName`u{201D}?" }
    $confirmPresetDeleteTitle = if ($Language -eq 'ru') { 'Удалить пресет?' } else { 'Delete preset?' }
    $confirmPresetDeleteDescription = if ($Language -eq 'ru') { "Удалить «$confirmPresetName»? Текущие настройки устройства сохранятся." } else { "Delete `u{201C}$confirmPresetName`u{201D}? Your current device settings will be kept." }
    # The first A3954 is the virtual device. Only the saved A3954 has a Forget action.
    $confirmSavedDevice = 'Liberty 4 Pro · test'
    $confirmSavedPattern = [regex]::Escape("Text name='$confirmSavedDevice'")
    $confirmForgetTitle = if ($Language -eq 'ru') { "Забыть ${confirmSavedDevice}?" } else { "Forget ${confirmSavedDevice}?" }
    $confirmForgetDescription = if ($Language -eq 'ru') { 'Устройство пропадёт из списка вместе с его профилями и пресетами в приложении. Сопряжение в Windows сохранится.' } else { 'The device leaves this list together with its profiles and presets in the app. Its pairing with Windows stays.' }
    $confirmMyDevices = if ($Language -eq 'ru') { 'Мои устройства' } else { 'My devices' }
    $confirmEqName = if ($Language -eq 'ru') { 'Эквалайзер' } else { 'Equalizer' }
    $confirmPresetsName = if ($Language -eq 'ru') { 'Быстрые пресеты' } else { 'Quick presets' }
    $confirmSettingsName = if ($Language -eq 'ru') { 'Настройки' } else { 'Settings' }
    $confirmAppearance = if ($Language -eq 'ru') { 'Внешний вид' } else { 'Appearance' }
    $confirmEqPagePattern = if ($Language -eq 'ru') { "Text name='Подберите профиль или настройте каждую частоту.'" } else { "Text name='Pick a profile or tune every frequency.'" }
    $confirmPresetPagePattern = if ($Language -eq 'ru') { "Text name='Один пресет. Ваши настройки.'" } else { "Text name='One preset. Your settings.'" }
    $confirmDevicesPagePattern = if ($Language -eq 'ru') { "Text name='Все знакомые наушники в одном месте.'" } else { "Text name='All your familiar headphones in one place.'" }
    $confirmProfilesEmpty = if ($Language -eq 'ru') { 'Сохраните текущий звук, чтобы вернуться к нему позже.' } else { 'Save the current sound to come back to it later.' }
    $confirmPresetEmpty = if ($Language -eq 'ru') { 'Ваш звук — в одном пресете' } else { 'Your sound, in one preset' }
    $confirmEqBottomPattern = if ($Language -eq 'ru') { "Button name='Открыть файл'" } else { "Button name='Open file'" }
    $confirmDevicesBottomPattern = if ($Language -eq 'ru') { "Text name='Ваш звук начинается здесь.'|Text name='Модель и сопряжённое устройство'" } else { "Text name='Your sound starts here.'|Text name='A model, then its paired device'" }
    $confirmRuns = if ($Language -eq 'ru') {
        @(
            @{ Size = '1280x820'; Width = 1280; Height = 820; Scale = '100'; Theme = 'light' },
            @{ Size = '800x600'; Width = 800; Height = 600; Scale = '100'; Theme = 'light' },
            @{ Size = '800x600'; Width = 800; Height = 600; Scale = '100'; Theme = 'dark' },
            @{ Size = '800x600'; Width = 800; Height = 600; Scale = '110'; Theme = 'light' },
            @{ Size = '800x600'; Width = 800; Height = 600; Scale = '110'; Theme = 'dark' },
            @{ Size = '800x600'; Width = 800; Height = 600; Scale = '125'; Theme = 'light' },
            @{ Size = '800x600'; Width = 800; Height = 600; Scale = '125'; Theme = 'dark' }
        )
    } else {
        @(
            @{ Size = '1280x820'; Width = 1280; Height = 820; Scale = '100'; Theme = 'light' },
            @{ Size = '800x600'; Width = 800; Height = 600; Scale = '125'; Theme = 'light' }
        )
    }
    foreach ($confirmRun in $confirmRuns) {
        $confirmCase = "at $($confirmRun.Size), $($confirmRun.Scale) %, $($confirmRun.Theme) theme"
        $confirmShotPrefix = "$($confirmRun.Size)-$($confirmRun.Scale)-$($confirmRun.Theme)"
        $confirmFirstRun = ($confirmRun.Size -eq '1280x820')
        $confirmConfig = Join-Path ([System.IO.Path]::GetTempPath()) ("openscl4-release-confirm-" + [guid]::NewGuid().ToString('n'))
        New-Item -ItemType Directory -Force $confirmConfig | Out-Null
        Set-Content -Path (Join-Path $confirmConfig 'openscl4-config.toml') -Value @"
language = "$Language"
theme = "$($confirmRun.Theme)"
contentScale = "$($confirmRun.Scale)"
tray = false
closeToTray = false
"@ -Encoding utf8
        $env:OPENSCL4_CONFIG_DIR = $confirmConfig
        Start-Sleep -Milliseconds 600
        $confirmProcess = Start-Process -FilePath $ExePath -PassThru
        $confirmHandle = [IntPtr]::Zero
        try {
            $confirmHandle = Initialize-AppWindow $confirmProcess.Id
            $handle = $confirmHandle
            $window = [System.Windows.Automation.AutomationElement]::FromHandle($confirmHandle)
            Open-ReleasePage $confirmMyDevices
            $confirmDpi = [PilotApp]::GetDpiForWindow($confirmHandle) / 96.0
            $confirmForgetPattern = "Button name='" + [regex]::Escape($confirmForgetDevice) + "'"
            $confirmReady = Wait-Tree $confirmForgetPattern 30
            Check "the release confirm run opens My devices with the saved A3954 record $confirmCase" (
                ($confirmReady -match $confirmForgetPattern) -and ($confirmReady -match $confirmSavedPattern))
            [PilotApp]::SetWindowPos($confirmHandle, [IntPtr]::Zero, 20, 10, [int][Math]::Round($confirmRun.Width * $confirmDpi) + 16, [int][Math]::Round($confirmRun.Height * $confirmDpi) + 40, 0x0040) | Out-Null
            Start-Sleep -Milliseconds 900
            $null = Wait-Tree $confirmForgetPattern 15
            if ($confirmFirstRun) { $null = Dump-Tree "Release window: destructive confirmations $confirmCase" }

            # Delete profile: create one through the Equalizer page's Save profile dialog, then its menu's Delete.
            Check "the release sidebar opens Equalizer for the confirm run $confirmCase" (Invoke-Named "^$([regex]::Escape($confirmEqName))$")
            $null = Wait-Tree 'Equalizer bands|Полосы эквалайзера' 20
            $confirmProfileTitlePattern = "Text name='" + [regex]::Escape($confirmProfileDeleteTitle) + "'"
            $confirmProfileMorePattern = "name='" + [regex]::Escape($confirmMoreProfile) + "'"
            $confirmProfileRowPattern = "name='" + [regex]::Escape($confirmProfileName) + "'"
            $confirmProfilePanelPattern = "Text name='" + [regex]::Escape($confirmProfilesHeading) + "'"
            $confirmProfileEmptyPattern = "Text name='" + [regex]::Escape($confirmProfilesEmpty) + "'"
            $confirmSavePattern = "Button name='" + [regex]::Escape($confirmSaveProfile) + "'"
            $confirmSaveTree = Wait-ScrolledTree $confirmSavePattern 30 20
            Check "the Equalizer page offers Save profile $confirmCase" ($confirmSaveTree -match $confirmSavePattern)
            Check "the Save profile dialog opens $confirmCase" (Invoke-Named "^$([regex]::Escape($confirmSaveProfile))$")
            $null = Wait-Tree ("Edit name='" + [regex]::Escape($confirmName) + "'") 15
            Check "the profile name can be written $confirmCase" (Set-Edit-Named-Text (Name-Pattern $confirmName) $confirmProfileName)
            Check "the Save profile dialog accepts the name $confirmCase" (Invoke-Named "^$([regex]::Escape($confirmSave))$")
            $null = Wait-Tree-Condition { param($tree) $tree -notmatch [regex]::Escape($confirmSaveProfileDescription) } 15
            $confirmProfileMenu = Wait-ScrolledTree ([regex]::Escape($confirmMoreProfile)) 30 20
            Check "the saved profile offers its menu $confirmCase" ($confirmProfileMenu -match [regex]::Escape($confirmMoreProfile))
            Check "the profile menu opens the Delete profile confirmation $confirmCase" (Open-ConfirmDeleteDialog -MoreLabel $confirmMoreProfile -DeleteLabel $confirmDelete -Title $confirmProfileDeleteTitle -Description $confirmProfileDeleteDescription)
            Save-Screenshot "confirm-profile-$confirmShotPrefix"
            $confirmProfileFocus = if ($confirmFirstRun) { "confirm-profile-focus-$confirmShotPrefix" } else { '' }
            Assert-ConfirmDialogLayout -Dialog 'Delete profile' -Title $confirmProfileDeleteTitle -Description $confirmProfileDeleteDescription -Action $confirmDelete -Case " $confirmCase" -FocusScreenshot $confirmProfileFocus
            $confirmProfileCross = Invoke-Named "^$([regex]::Escape($confirmClose))$"
            $confirmProfileClosed = Wait-Tree-Confirmed -Condition {
                param($tree)
                $tree -notmatch $confirmProfileTitlePattern
            } -TimeoutSeconds 10
            Check "the Delete profile confirmation closes with its cross $confirmCase" ($confirmProfileCross -and $confirmProfileClosed.Confirmed)
            $confirmProfileAfterClose = if ($confirmProfileClosed.Confirmed) { Wait-ScrolledTree ([regex]::Escape($confirmMoreProfile)) 24 } else { $confirmProfileClosed.Tree }
            Check "the closed Delete profile confirmation keeps the profile $confirmCase" ($confirmProfileClosed.Confirmed -and ($confirmProfileAfterClose -match [regex]::Escape($confirmMoreProfile)))
            Check "the profile menu opens Delete profile again $confirmCase" (Open-ConfirmDeleteDialog -MoreLabel $confirmMoreProfile -DeleteLabel $confirmDelete -Title $confirmProfileDeleteTitle -Description $confirmProfileDeleteDescription)
            Check "Cancel can be focused in the Delete profile confirmation $confirmCase" (Focus-Named (Name-Pattern $confirmCancel))
            Press-Key 0x20
            $confirmProfileCancelled = Wait-Tree-Confirmed -Condition {
                param($tree)
                $tree -notmatch $confirmProfileTitlePattern
            } -TimeoutSeconds 10
            $confirmProfileAfterCancel = if ($confirmProfileCancelled.Confirmed) { Wait-ScrolledTree ([regex]::Escape($confirmMoreProfile)) 24 } else { $confirmProfileCancelled.Tree }
            Check "Space on Cancel closes Delete profile and keeps the profile $confirmCase" ($confirmProfileCancelled.Confirmed -and ($confirmProfileAfterCancel -match [regex]::Escape($confirmMoreProfile)))
            Check "the profile menu opens Delete profile for its action $confirmCase" (Open-ConfirmDeleteDialog -MoreLabel $confirmMoreProfile -DeleteLabel $confirmDelete -Title $confirmProfileDeleteTitle -Description $confirmProfileDeleteDescription)
            Check "Cancel can be focused for the Delete profile keyboard confirmation $confirmCase" (Focus-Named (Name-Pattern $confirmCancel))
            Press-Tab
            Start-Sleep -Milliseconds 250
            $confirmFocusedProfile = Focused-Element
            Check "Tab reaches Delete profile before Enter $confirmCase" (($null -ne $confirmFocusedProfile) -and ($confirmFocusedProfile.Current.Name -eq $confirmDelete))
            Press-Key 0x0D
            $confirmProfileDeleted = Wait-Tree-Confirmed -Condition {
                param($tree)
                $tree -notmatch $confirmProfileTitlePattern
            } -TimeoutSeconds 15
            Check "the Delete profile confirmation closes after Enter $confirmCase" $confirmProfileDeleted.Confirmed
            $confirmProfileLeftTree = ''
            $confirmProfileScan = [pscustomobject]@{ Complete = $false; Tree = ''; Steps = 0; Error = 'the confirmation did not close' }
            if ($confirmProfileDeleted.Confirmed) {
                $null = Invoke-Named "^$([regex]::Escape($confirmMyDevices))$"
                $confirmProfileLeftTree = Wait-ScrolledTree $confirmDevicesPagePattern 12 15
                $null = Invoke-Named "^$([regex]::Escape($confirmEqName))$"
                $confirmProfileScan = Read-FullPageTree -TopPattern $confirmEqPagePattern -BottomPattern $confirmEqBottomPattern
            }
            Check "the Equalizer page reopens after Delete profile $confirmCase" ($confirmProfileDeleted.Confirmed -and ($confirmProfileLeftTree -match $confirmDevicesPagePattern) -and $confirmProfileScan.Complete -and ($confirmProfileScan.Tree -match $confirmEqPagePattern))
            $confirmProfilePost = Test-DeletionPostcondition -Tree $confirmProfileScan.Tree -DialogPattern $confirmProfileTitlePattern -RequiredPatterns @($confirmEqPagePattern, $confirmProfilePanelPattern, $confirmProfileEmptyPattern) -AbsentPatterns @($confirmProfileMorePattern, $confirmProfileRowPattern)
            Check "Enter on the focused Delete profile action removes the profile $confirmCase" ($confirmProfileScan.Complete -and $confirmProfilePost.Passed)
            Check "the Delete profile confirmation leaves the empty My profiles state reachable $confirmCase" ($confirmProfileScan.Complete -and ($confirmProfileScan.Tree -match $confirmProfilePanelPattern) -and ($confirmProfileScan.Tree -match $confirmProfileEmptyPattern))

            # Delete preset: create one through Quick presets, finish its editor, then use its card menu's Delete.
            Check "the release sidebar opens Quick presets for the confirm run $confirmCase" (Invoke-Named "^$([regex]::Escape($confirmPresetsName))$")
            $confirmCreatePattern = "Button name='" + [regex]::Escape($confirmCreatePreset) + "'"
            $confirmPresetsReady = Wait-Tree $confirmCreatePattern 20
            Check "the Quick presets page offers Create preset $confirmCase" ($confirmPresetsReady -match $confirmCreatePattern)
            Check "the Create preset dialog opens $confirmCase" (Invoke-Named "^$([regex]::Escape($confirmCreatePreset))$")
            $null = Wait-Tree ("Edit name='" + [regex]::Escape($confirmName) + "'") 15
            Check "the preset name can be written $confirmCase" (Set-Edit-Named-Text (Name-Pattern $confirmName) $confirmPresetName)
            Check "the Create preset dialog accepts the name $confirmCase" (Invoke-Named "^$([regex]::Escape($confirmCreate))$")
            Close-NewPresetEditor " $confirmCase"
            $confirmPresetTitlePattern = "Text name='" + [regex]::Escape($confirmPresetDeleteTitle) + "'"
            $confirmPresetMorePattern = "name='" + [regex]::Escape($confirmMorePreset) + "'"
            $confirmPresetTextPattern = "Text name='" + [regex]::Escape($confirmPresetName) + "'"
            $confirmPresetEmptyPattern = "Text name='" + [regex]::Escape($confirmPresetEmpty) + "'"
            $confirmPresetMenu = Wait-ScrolledTree ([regex]::Escape($confirmMorePreset)) 24 15
            Check "the saved preset offers its menu $confirmCase" ($confirmPresetMenu -match [regex]::Escape($confirmMorePreset))
            Check "the preset menu opens the Delete preset confirmation $confirmCase" (Open-ConfirmDeleteDialog -MoreLabel $confirmMorePreset -DeleteLabel $confirmDelete -Title $confirmPresetDeleteTitle -Description $confirmPresetDeleteDescription)
            Save-Screenshot "confirm-preset-$confirmShotPrefix"
            $confirmPresetFocus = if ($confirmFirstRun) { "confirm-preset-focus-$confirmShotPrefix" } else { '' }
            Assert-ConfirmDialogLayout -Dialog 'Delete preset' -Title $confirmPresetDeleteTitle -Description $confirmPresetDeleteDescription -Action $confirmDelete -Case " $confirmCase" -FocusScreenshot $confirmPresetFocus
            $confirmPresetCross = Invoke-Named "^$([regex]::Escape($confirmClose))$"
            $confirmPresetClosed = Wait-Tree-Confirmed -Condition {
                param($tree)
                $tree -notmatch $confirmPresetTitlePattern
            } -TimeoutSeconds 10
            Check "the Delete preset confirmation closes with its cross $confirmCase" ($confirmPresetCross -and $confirmPresetClosed.Confirmed)
            $confirmPresetAfterClose = if ($confirmPresetClosed.Confirmed) { Wait-ScrolledTree ([regex]::Escape($confirmMorePreset)) 24 } else { $confirmPresetClosed.Tree }
            Check "the closed Delete preset confirmation keeps the preset $confirmCase" ($confirmPresetClosed.Confirmed -and ($confirmPresetAfterClose -match [regex]::Escape($confirmMorePreset)))
            Check "the preset menu opens Delete preset again $confirmCase" (Open-ConfirmDeleteDialog -MoreLabel $confirmMorePreset -DeleteLabel $confirmDelete -Title $confirmPresetDeleteTitle -Description $confirmPresetDeleteDescription)
            Check "Cancel can be focused in the Delete preset confirmation $confirmCase" (Focus-Named (Name-Pattern $confirmCancel))
            Press-Key 0x20
            $confirmPresetCancelled = Wait-Tree-Confirmed -Condition {
                param($tree)
                $tree -notmatch $confirmPresetTitlePattern
            } -TimeoutSeconds 10
            $confirmPresetAfterCancel = if ($confirmPresetCancelled.Confirmed) { Wait-ScrolledTree ([regex]::Escape($confirmMorePreset)) 24 } else { $confirmPresetCancelled.Tree }
            Check "Space on Cancel closes Delete preset and keeps the preset $confirmCase" ($confirmPresetCancelled.Confirmed -and ($confirmPresetAfterCancel -match [regex]::Escape($confirmMorePreset)))
            Check "the preset menu opens Delete preset for its action $confirmCase" (Open-ConfirmDeleteDialog -MoreLabel $confirmMorePreset -DeleteLabel $confirmDelete -Title $confirmPresetDeleteTitle -Description $confirmPresetDeleteDescription)
            Check "Cancel can be focused for the Delete preset keyboard confirmation $confirmCase" (Focus-Named (Name-Pattern $confirmCancel))
            Press-Tab
            Start-Sleep -Milliseconds 250
            $confirmFocusedPreset = Focused-Element
            Check "Tab reaches Delete preset before Enter $confirmCase" (($null -ne $confirmFocusedPreset) -and ($confirmFocusedPreset.Current.Name -eq $confirmDelete))
            Press-Key 0x0D
            $confirmPresetDeleted = Wait-Tree-Confirmed -Condition {
                param($tree)
                $tree -notmatch $confirmPresetTitlePattern
            } -TimeoutSeconds 15
            Check "the Delete preset confirmation closes after Enter $confirmCase" $confirmPresetDeleted.Confirmed
            $confirmPresetLeftTree = ''
            $confirmPresetScan = [pscustomobject]@{ Complete = $false; Tree = ''; Steps = 0; Error = 'the confirmation did not close' }
            if ($confirmPresetDeleted.Confirmed) {
                $null = Invoke-Named "^$([regex]::Escape($confirmMyDevices))$"
                $confirmPresetLeftTree = Wait-ScrolledTree $confirmDevicesPagePattern 12 15
                $null = Invoke-Named "^$([regex]::Escape($confirmPresetsName))$"
                $confirmPresetScan = Read-FullPageTree -TopPattern $confirmPresetPagePattern -BottomPattern $confirmPresetEmptyPattern
            }
            Check "the Quick presets page reopens after Delete preset $confirmCase" ($confirmPresetDeleted.Confirmed -and ($confirmPresetLeftTree -match $confirmDevicesPagePattern) -and $confirmPresetScan.Complete -and ($confirmPresetScan.Tree -match $confirmPresetPagePattern))
            $confirmPresetPost = Test-DeletionPostcondition -Tree $confirmPresetScan.Tree -DialogPattern $confirmPresetTitlePattern -RequiredPatterns @($confirmPresetPagePattern, $confirmCreatePattern, $confirmPresetEmptyPattern) -AbsentPatterns @($confirmPresetMorePattern, $confirmPresetTextPattern)
            Check "Enter on the focused Delete preset action removes the preset $confirmCase" ($confirmPresetScan.Complete -and $confirmPresetPost.Passed)
            Check "the Delete preset confirmation leaves the empty presets state reachable $confirmCase" ($confirmPresetScan.Complete -and ($confirmPresetScan.Tree -match $confirmPresetEmptyPattern))

            # Forget the saved A3954 last. The active virtual device and the other saved cards stay.
            Check "the release sidebar opens My devices for the Forget confirmation $confirmCase" (Invoke-Named "^$([regex]::Escape($confirmMyDevices))$")
            $confirmDevicesReady = Wait-Tree $confirmForgetPattern 20
            Check "the release My devices card offers Forget $confirmCase" ($confirmDevicesReady -match $confirmForgetPattern)
            $confirmForgetTitlePattern = "Text name='" + [regex]::Escape($confirmForgetTitle) + "'"
            $confirmForgetDescriptionPattern = [regex]::Escape($confirmForgetDescription)
            $confirmForgetOpened = Invoke-Card-Action 'A3954' $confirmForgetDevice
            $confirmForgetDialog = Wait-Tree-Confirmed -Condition {
                param($tree)
                ($tree -match $confirmForgetTitlePattern) -and ($tree -match $confirmForgetDescriptionPattern)
            } -TimeoutSeconds 15
            Check "the release Forget dialog opens $confirmCase" ($confirmForgetOpened -and $confirmForgetDialog.Confirmed)
            Save-Screenshot "confirm-forget-$confirmShotPrefix"
            $confirmForgetFocus = if ($confirmFirstRun) { "confirm-forget-focus-$confirmShotPrefix" } else { '' }
            Assert-ConfirmDialogLayout -Dialog 'Forget' -Title $confirmForgetTitle -Description $confirmForgetDescription -Action $confirmForgetAction -Case " $confirmCase" -FocusScreenshot $confirmForgetFocus
            $confirmForgetCross = Invoke-Named "^$([regex]::Escape($confirmClose))$"
            $confirmForgetClosed = Wait-Tree-Confirmed -Condition {
                param($tree)
                $tree -notmatch $confirmForgetTitlePattern
            } -TimeoutSeconds 10
            Check "the Forget confirmation closes with its cross $confirmCase" ($confirmForgetCross -and $confirmForgetClosed.Confirmed)
            $confirmForgetAfterClose = if ($confirmForgetClosed.Confirmed) { Wait-ScrolledTree $confirmSavedPattern 36 15 } else { $confirmForgetClosed.Tree }
            Check "the closed Forget confirmation keeps the record $confirmCase" ($confirmForgetClosed.Confirmed -and ($confirmForgetAfterClose -match $confirmSavedPattern))
            $confirmForgetReopenInvoked = Invoke-Card-Action 'A3954' $confirmForgetDevice
            $confirmForgetReopened = Wait-Tree-Confirmed -Condition {
                param($tree)
                ($tree -match $confirmForgetTitlePattern) -and ($tree -match $confirmForgetDescriptionPattern)
            } -TimeoutSeconds 15
            Check "the release Forgot record opens its confirmation again $confirmCase" ($confirmForgetReopenInvoked -and $confirmForgetReopened.Confirmed)
            Check "Cancel can be focused in the Forget confirmation $confirmCase" (Focus-Named (Name-Pattern $confirmCancel))
            $confirmForgetCancelInvoked = Invoke-Named "^$([regex]::Escape($confirmCancel))$"
            $confirmForgetCancelled = Wait-Tree-Confirmed -Condition {
                param($tree)
                $tree -notmatch $confirmForgetTitlePattern
            } -TimeoutSeconds 10
            Check "the Forget confirmation can be cancelled $confirmCase" ($confirmForgetCancelInvoked -and $confirmForgetCancelled.Confirmed)
            $confirmForgetAfterCancel = if ($confirmForgetCancelled.Confirmed) { Wait-ScrolledTree $confirmSavedPattern 36 15 } else { $confirmForgetCancelled.Tree }
            Check "the cancelled Forget confirmation keeps the record $confirmCase" ($confirmForgetCancelled.Confirmed -and ($confirmForgetAfterCancel -match $confirmSavedPattern))
            $confirmForgetActionInvoked = Invoke-Card-Action 'A3954' $confirmForgetDevice
            $confirmForgetReady = Wait-Tree-Confirmed -Condition {
                param($tree)
                ($tree -match $confirmForgetTitlePattern) -and ($tree -match $confirmForgetDescriptionPattern)
            } -TimeoutSeconds 15
            Check "the release Forgot record opens its confirmation for its action $confirmCase" ($confirmForgetActionInvoked -and $confirmForgetReady.Confirmed)
            Check "Cancel can be focused for the Forget keyboard confirmation $confirmCase" (Focus-Named (Name-Pattern $confirmCancel))
            Press-Tab
            Start-Sleep -Milliseconds 250
            $confirmFocusedForget = Focused-Element
            Check "Tab reaches Forget before Enter $confirmCase" (($null -ne $confirmFocusedForget) -and ($confirmFocusedForget.Current.Name -eq $confirmForgetAction))
            Press-Key 0x0D
            $confirmForgotten = Wait-Tree-Confirmed -Condition {
                param($tree)
                $tree -notmatch $confirmForgetTitlePattern
            } -TimeoutSeconds 15
            Check "the Forget confirmation closes after Enter $confirmCase" $confirmForgotten.Confirmed
            $confirmForgetLeft = $false
            $confirmForgetReopenedTree = ''
            $confirmForgetScan = [pscustomobject]@{ Complete = $false; Tree = ''; Steps = 0; Error = 'the confirmation did not close' }
            if ($confirmForgotten.Confirmed) {
                $null = Invoke-Named "^$([regex]::Escape($confirmSettingsName))$"
                $confirmForgetSettingsTree = Wait-ScrolledTree ([regex]::Escape($confirmAppearance)) 12 15
                $confirmForgetLeft = $confirmForgetSettingsTree -match [regex]::Escape($confirmAppearance)
                $null = Invoke-Named "^$([regex]::Escape($confirmMyDevices))$"
                $confirmForgetReopenedTree = Wait-ScrolledTree $confirmDevicesPagePattern 12 15
                $confirmForgetScan = Read-FullPageTree -TopPattern $confirmDevicesPagePattern -BottomPattern $confirmDevicesBottomPattern
            }
            Check "the My devices page reopens after Forget $confirmCase" ($confirmForgotten.Confirmed -and $confirmForgetLeft -and ($confirmForgetReopenedTree -match $confirmDevicesPagePattern) -and $confirmForgetScan.Complete)
            $confirmForgetPost = Test-DeletionPostcondition -Tree $confirmForgetScan.Tree -DialogPattern $confirmForgetTitlePattern -RequiredPatterns @(
                $confirmDevicesPagePattern,
                [regex]::Escape("Text name='Liberty 4 Pro'"),
                [regex]::Escape("Text name='Space One Pro · test'"),
                [regex]::Escape("Text name='P20i / P25i / R50i · test'")
            ) -AbsentPatterns @($confirmSavedPattern)
            Check "Enter on the focused Forget action removes the saved A3954 record $confirmCase" ($confirmForgotten.Confirmed -and $confirmForgetScan.Complete -and $confirmForgetPost.Passed)

            [PilotApp]::PostMessage($confirmHandle, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
            $confirmClosed = $confirmProcess.WaitForExit(20000)
            Check "the release confirm run closes with success $confirmCase" ($confirmClosed -and $confirmProcess.ExitCode -eq 0)
        }
        finally {
            if ($null -ne $confirmProcess -and -not $confirmProcess.HasExited) {
                $confirmProcess.Kill()
                $confirmProcess.WaitForExit(5000) | Out-Null
            }
            Remove-Item -Recurse -Force $confirmConfig -ErrorAction SilentlyContinue
        }
        Start-Sleep -Milliseconds 600
    }
    $env:OPENSCL4_CONFIG_DIR = $configDirectory

    $pageConfig = Join-Path ([System.IO.Path]::GetTempPath()) ("openscl4-release-page-" + [guid]::NewGuid().ToString('n'))
    New-Item -ItemType Directory -Force $pageConfig | Out-Null
    Set-Content -Path (Join-Path $pageConfig 'openscl4-config.toml') -Value @"
language = "$Language"
tray = false
closeToTray = false
"@ -Encoding utf8
    $env:OPENSCL4_CONFIG_DIR = $pageConfig
    $script:releasePageProcess = Start-Process -FilePath $ExePath -PassThru
    try {
        $handle = Initialize-AppWindow $script:releasePageProcess.Id
        $window = [System.Windows.Automation.AutomationElement]::FromHandle($handle)
        $comfortPage = if ($Language -eq 'ru') { 'Комфорт' } else { 'Comfort' }
        $wearingTitle = if ($Language -eq 'ru') { 'Обнаружение наушника в ухе' } else { 'Wearing detection' }
        Open-ReleasePage $comfortPage
        $pageTree = Wait-Tree ([regex]::Escape($wearingTitle)) 30
        $null = Dump-Tree 'Release window: Comfort device page'
        Check 'the release window opens a device settings page' ($pageTree -match [regex]::Escape($comfortPage))
        $focusedToggle = $null
        for ($index = 0; $index -lt 80; $index++) {
            Press-Tab
            $focused = Focused-Element
            if ($null -eq $focused) { continue }
            $pattern = $null
            if ($focused.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$pattern)) {
                $focusedToggle = $focused
                break
            }
        }
        Check 'Tab reaches a shared Toggle on a device page' ($null -ne $focusedToggle)
        if ($null -ne $focusedToggle) {
            $toggleName = $focusedToggle.Current.Name
            $log.Add("device page Toggle focus: $toggleName")
            Save-Screenshot 'release-comfort-toggle-focus'
            Check 'the device page Toggle is enabled in the accessibility tree' ($focusedToggle.Current.IsEnabled)
            $before = Toggle-State (Name-Pattern $toggleName)
            Press-Key 0x20
            $changed = $false
            for ($attempt = 0; $attempt -lt 40; $attempt++) {
                Start-Sleep -Milliseconds 300
                if ((Toggle-State (Name-Pattern $toggleName)) -ne $before) { $changed = $true; break }
            }
            Check 'Space acts on a device page Toggle' $changed
        }
    }
    finally {
        if ($null -ne $script:releasePageProcess -and -not $script:releasePageProcess.HasExited) {
            $script:releasePageProcess.Kill()
            $script:releasePageProcess.WaitForExit(5000) | Out-Null
        }
        Remove-Item -Recurse -Force $pageConfig -ErrorAction SilentlyContinue
    }

    # --- the Segmented focus ring follows the focused option at every content scale and in both themes (#354) ---
    # The ring is drawn around the option the layout sizes, not around the group (components/settings.slint). Each run
    # starts on a fresh configuration seeded with the language, the theme and the application content scale, because
    # the 125 % page folds and the appearance rows have to be read at their own layout. The geometry comes from the
    # accessibility tree: every choice publishes one group, its options are separate rectangles inside it, and Tab
    # moves the focus from one option rectangle to the next, so the ring wrapped by the headless test is the focused
    # option's own rectangle. One screenshot per scale and theme shows it around the option.
    # The device-page phase above leaves the development seam on the Comfort page; these runs start on Settings.
    $ringRows = @(
        @{ Title = $themeTitle; Options = @($followSystem, $lightName, $darkName) },
        @{ Title = $contentScaleTitle; Options = @('100%', '110%', '125%') },
        @{ Title = $deviceColorTitle; Options = @($asThemeName, $silverName, $blackName) }
    )
    foreach ($ringTheme in @('light', 'dark')) {
        foreach ($ringScale in @('100', '110', '125')) {
            $ringCase = "at content scale $ringScale % $ringTheme theme"
            $ringConfig = Join-Path ([System.IO.Path]::GetTempPath()) ("openscl4-release-focus-ring-$ringTheme-$ringScale-" + [guid]::NewGuid().ToString('n'))
            New-Item -ItemType Directory -Force $ringConfig | Out-Null
            Set-Content -Path (Join-Path $ringConfig 'openscl4-config.toml') -Value @"
language = "$Language"
theme = "$ringTheme"
contentScale = "$ringScale"
tray = false
closeToTray = false
"@ -Encoding utf8
            $env:OPENSCL4_CONFIG_DIR = $ringConfig
            # The previous run releases the app's single-instance claim as it leaves; give the next start its moment.
            Start-Sleep -Milliseconds 800
            $ringHandle = [IntPtr]::Zero
            $ringProcess = Start-Process -FilePath $ExePath -PassThru
            try {
                $ringHandle = Initialize-AppWindow $ringProcess.Id
                $handle = $ringHandle
                $window = [System.Windows.Automation.AutomationElement]::FromHandle($ringHandle)
                Open-ReleasePage $settingsName
                $ringDpi = [PilotApp]::GetDpiForWindow($ringHandle) / 96.0
                # The demo session connects after the window opens and republishes the page, which drops a focus set
                # before it: wait for the connected state and let that layout pass settle before reading geometry.
                $null = Wait-Tree ([regex]::Escape("Text name='$connectedLabel'")) 30
                Start-Sleep -Milliseconds 1500
                $null = Scroll-Top
                # The lowest of the three rows is the readiness marker: when it is in the tree, all three are drawn.
                $ringTree = Wait-Tree ([regex]::Escape("Group name='$deviceColorTitle'")) 20
                if (-not ($ringTree -match [regex]::Escape("Group name='$deviceColorTitle'"))) {
                    Scroll-Window 1
                    $null = Wait-Tree ([regex]::Escape("Group name='$deviceColorTitle'")) 10
                }
                foreach ($ringRow in $ringRows) {
                    # One screenshot per scale and theme, with the ring on the Theme choice's second option.
                    $ringScreenshot = if ($ringRow.Title -eq $themeTitle) { "release-segmented-focus-$ringScale-$ringTheme" } else { '' }
                    Assert-SegmentedRingGeometry -Title $ringRow.Title -Options $ringRow.Options -Case $ringCase -Dpi $ringDpi -Screenshot $ringScreenshot
                }
            }
            finally {
                if ($null -ne $ringProcess -and -not $ringProcess.HasExited) {
                    if ($ringHandle -ne [IntPtr]::Zero) {
                        [PilotApp]::PostMessage($ringHandle, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
                        for ($attempt = 0; $attempt -lt 40; $attempt++) {
                            if ($ringProcess.HasExited) { break }
                            Start-Sleep -Milliseconds 250
                        }
                    }
                    if (-not $ringProcess.HasExited) { $ringProcess.Kill(); $ringProcess.WaitForExit(5000) | Out-Null }
                }
                Remove-Item -Recurse -Force $ringConfig -ErrorAction SilentlyContinue
                $env:OPENSCL4_CONFIG_DIR = $configDirectory
            }
        }
    }

    # --- the Sound mode page in the release window (#355) ---
    # The section pages are shared by both windows: the release controller publishes the same device pages, so the
    # Sound mode aside is checked here as the pilot run checks it in its content-scale phase. The page opens from the
    # debug-only start-page seam; every line of the aside card has to be inside the window, and at the minimum
    # 800 x 700 window the window's own scroll has to reach the card's last line.
    if ($null -ne $releaseProcess -and -not $releaseProcess.HasExited) {
        $releaseProcess.Kill()
        $releaseProcess.WaitForExit(5000) | Out-Null
    }
    Start-Sleep -Seconds 1
    $soundConfig = Join-Path ([System.IO.Path]::GetTempPath()) ("openscl4-release-sound-" + [guid]::NewGuid().ToString('n'))
    New-Item -ItemType Directory -Force $soundConfig | Out-Null
    Set-Content -Path (Join-Path $soundConfig 'openscl4-config.toml') -Value @"
language = "$Language"
tray = false
closeToTray = false
"@ -Encoding utf8
    $env:OPENSCL4_CONFIG_DIR = $soundConfig
    $script:releaseSoundProcess = Start-Process -FilePath $ExePath -PassThru
    try {
        $handle = Initialize-AppWindow $script:releaseSoundProcess.Id
        $window = [System.Windows.Automation.AutomationElement]::FromHandle($handle)
        $soundMode = if ($Language -eq 'ru') { 'Режим звука' } else { 'Sound mode' }
        Open-ReleasePage $soundMode
        $soundTitle = if ($Language -eq 'ru') { 'Выбранная сила сохраняется.' } else { 'Your strength is remembered.' }
        $soundExplanation = if ($Language -eq 'ru') { 'При возвращении к шумоподавлению' } else { 'Back in noise canceling' }
        $soundNoise = if ($Language -eq 'ru') { 'Уменьшает окружающий шум.' } else { 'Lowers the noise around you.' }
        $soundTransparency = if ($Language -eq 'ru') { 'Оставляет окружающие звуки слышимыми.' } else { 'Keeps the sounds around you audible.' }
        $soundNormal = if ($Language -eq 'ru') { 'Без обработки окружающего звука.' } else { 'No processing of ambient sound.' }
        $soundLines = @($soundTitle, $soundExplanation, $soundNoise, $soundTransparency, $soundNormal)
        $soundDpi = [PilotApp]::GetDpiForWindow($handle) / 96.0
        $soundTree = Wait-Tree ([regex]::Escape($soundTitle)) 30
        $null = Dump-Tree 'Release window: Sound mode page'
        Check 'the release window opens the Sound mode page' (($soundTree -match [regex]::Escape($soundMode)) -and ($soundTree -match [regex]::Escape($soundTitle)))
        $soundWindow = New-Object PilotApp+Rect
        [PilotApp]::GetWindowRect($handle, [ref]$soundWindow) | Out-Null
        $soundMissing = @()
        $soundOutside = @()
        foreach ($soundLine in $soundLines) {
            $null = Scroll-Tree ([regex]::Escape($soundLine)) 20
            $soundElement = Find-Element ([regex]::Escape($soundLine))
            if ($null -eq $soundElement) { $soundMissing += $soundLine; continue }
            $soundRect = $soundElement.Current.BoundingRectangle
            if ($soundElement.Current.IsOffscreen -or $soundRect.Left -lt $soundWindow.Left - 1 -or $soundRect.Right -gt $soundWindow.Right + 1 -or $soundRect.Top -lt $soundWindow.Top - 1 -or $soundRect.Bottom -gt $soundWindow.Bottom + 1) {
                $soundOutside += "$soundLine at $([Math]::Round($soundRect.Left))..$([Math]::Round($soundRect.Right)) x $([Math]::Round($soundRect.Top))..$([Math]::Round($soundRect.Bottom))"
            }
        }
        Check "the release window draws the Sound mode aside title, explanation and three tips (missing: $($soundMissing -join ', '))" ($soundMissing.Count -eq 0)
        Check "every release-window Sound mode aside line is inside the window (outside: $($soundOutside -join '; '))" ($soundOutside.Count -eq 0)
        $soundLastElement = $null
        Scroll-Top
        for ($soundScroll = 0; $soundScroll -lt 20; $soundScroll++) {
            $soundLastElement = Find-Element ([regex]::Escape($soundNormal))
            if ($null -ne $soundLastElement -and -not $soundLastElement.Current.IsOffscreen) { break }
            Scroll-Window 1
        }
        Check 'the release window draws the Sound mode aside last line on screen' (($null -ne $soundLastElement) -and -not $soundLastElement.Current.IsOffscreen)
        Save-Screenshot 'release-sound-mode'

        # The minimum 800 x 700 window: one column, and the window's own scroll reaches the card's last line.
        [PilotApp]::SetWindowPos($handle, [IntPtr]::Zero, 20, 10, [int][Math]::Round(800 * $soundDpi) + 16, [int][Math]::Round(700 * $soundDpi) + 40, 0x0040) | Out-Null
        Start-Sleep -Milliseconds 900
        $soundMinWindow = New-Object PilotApp+Rect
        [PilotApp]::GetWindowRect($handle, [ref]$soundMinWindow) | Out-Null
        $soundMinLast = $null
        Scroll-Top
        for ($soundScroll = 0; $soundScroll -lt 24; $soundScroll++) {
            $soundMinLast = Find-Element ([regex]::Escape($soundNormal))
            if ($null -ne $soundMinLast -and -not $soundMinLast.Current.IsOffscreen) { break }
            Scroll-Window 1
        }
        $soundMinLastBottom = if ($null -eq $soundMinLast) { 'absent' } else { [Math]::Round($soundMinLast.Current.BoundingRectangle.Bottom) }
        Check "the minimum release window scrolls to the Sound mode aside last line (bottom $soundMinLastBottom of window $($soundMinWindow.Bottom))" (($null -ne $soundMinLast) -and ($soundMinLast.Current.BoundingRectangle.Bottom -le $soundMinWindow.Bottom))
        $soundMinMissing = @()
        foreach ($soundLine in $soundLines) {
            $null = Scroll-Tree ([regex]::Escape($soundLine)) 24
            $soundMinElement = Find-Element ([regex]::Escape($soundLine))
            if ($null -eq $soundMinElement) { $soundMinMissing += $soundLine; continue }
            $soundMinRect = $soundMinElement.Current.BoundingRectangle
            if ($soundMinElement.Current.IsOffscreen -or $soundMinRect.Left -lt $soundMinWindow.Left - 1 -or $soundMinRect.Right -gt $soundMinWindow.Right + 1 -or $soundMinRect.Top -lt $soundMinWindow.Top - 1 -or $soundMinRect.Bottom -gt $soundMinWindow.Bottom + 1) { $soundMinMissing += "$soundLine outside the window" }
        }
        Check "the minimum release window reaches every Sound mode aside line (unreachable: $($soundMinMissing -join '; '))" ($soundMinMissing.Count -eq 0)
        Save-Screenshot 'release-sound-mode-800x700'
    }
    finally {
        if ($null -ne $script:releaseSoundProcess -and -not $script:releaseSoundProcess.HasExited) {
            $script:releaseSoundProcess.Kill()
            $script:releaseSoundProcess.WaitForExit(5000) | Out-Null
        }
        Remove-Item -Recurse -Force $soundConfig -ErrorAction SilentlyContinue
    }
}

# The pilot window's Settings page and its segmented focus rings (#354). The pilot is the other entry path into the
# same window: it renders the same shared Settings page through the modular backend (#358), so the ring is measured on
# it as well — Theme, Content scale and Device color — including Space/Enter on each choice and one screenshot of each
# focused option. The app's own appearance settings need no device session, so this run starts the window on a fresh
# configuration without one.
function Invoke-PilotSettingsRingScenario {
    $appearance = if ($Language -eq 'ru') { 'Внешний вид' } else { 'Appearance' }
    $settingsName = if ($Language -eq 'ru') { 'Настройки' } else { 'Settings' }
    $themeTitle = if ($Language -eq 'ru') { 'Тема' } else { 'Theme' }
    $scaleTitle = if ($Language -eq 'ru') { 'Масштаб содержимого' } else { 'Content scale' }
    $deviceColorTitle = if ($Language -eq 'ru') { 'Цвет устройства на рисунках' } else { 'Device color in pictures' }
    $followSystem = if ($Language -eq 'ru') { 'Как в системе' } else { 'Follow system' }
    $lightName = if ($Language -eq 'ru') { 'Светлая' } else { 'Light' }
    $darkName = if ($Language -eq 'ru') { 'Тёмная' } else { 'Dark' }
    $asThemeName = if ($Language -eq 'ru') { 'Как тема' } else { 'As the theme' }
    $silverName = if ($Language -eq 'ru') { 'Серебристый' } else { 'Silver' }
    $blackName = if ($Language -eq 'ru') { 'Чёрный' } else { 'Black' }
    $settingsConfig = Join-Path $configDirectory 'openscl4-config.toml'
    $pilotCase = 'in the pilot window'

    $tree = Wait-Tree ([regex]::Escape("TabItem name='$settingsName'")) 30
    $null = Dump-Tree 'Pilot window: the first page'
    Check 'the pilot window offers the Settings page' ($tree -match [regex]::Escape("TabItem name='$settingsName'"))
    Check 'the pilot Settings entry can be focused with the keyboard' (Focus-Named (Name-Pattern $settingsName))
    Press-Key 0x20
    $null = Wait-Tree ([regex]::Escape($appearance)) 20
    # The navigation's layout swap can drop a focus set with it: let the page settle before the ring walk.
    Start-Sleep -Milliseconds 1200
    $null = Scroll-Top
    $pilotTree = Dump-Tree 'Pilot window: Settings page'
    Check 'the pilot Settings page shows the appearance panel' (
        ($pilotTree -match [regex]::Escape($appearance)) -and ($pilotTree -match [regex]::Escape($themeTitle)) -and
        ($pilotTree -match [regex]::Escape($scaleTitle)) -and ($pilotTree -match [regex]::Escape($deviceColorTitle)))
    $pilotDpi = [PilotApp]::GetDpiForWindow($handle) / 96.0
    Assert-SegmentedRingGeometry -Title $themeTitle -Options @($followSystem, $lightName, $darkName) -Case $pilotCase -Dpi $pilotDpi -Screenshot 'settings-ring-theme'
    Assert-SegmentedRingGeometry -Title $scaleTitle -Options @('100%', '110%', '125%') -Case $pilotCase -Dpi $pilotDpi -Screenshot 'settings-ring-scale'
    Assert-SegmentedRingGeometry -Title $deviceColorTitle -Options @($asThemeName, $silverName, $blackName) -Case $pilotCase -Dpi $pilotDpi -Screenshot 'settings-ring-device-color'

    # Space and Enter still choose the option the ring is on, and the run leaves the configuration in the defaults the
    # other phases expect (dark theme, 125 %, the theme-following colour).
    $null = Focus-Named (Name-Pattern $lightName)
    Press-Key 0x20
    Check 'Space on a Theme option saves the light theme in the pilot window' (Wait-Config 'theme = "light"')
    $null = Focus-Named (Name-Pattern $darkName)
    Press-Key 0x0D
    Check 'Enter on a Theme option saves the dark theme in the pilot window' (Wait-Config 'theme = "dark"')
    $null = Focus-Named '^100%$'
    Press-Key 0x20
    Check 'Space on a Content scale option saves 100% in the pilot window' (Wait-Config 'contentScale = "100"')
    Start-Sleep -Milliseconds 800
    $null = Focus-Named '^125%$'
    Press-Key 0x0D
    Check 'Enter on a Content scale option saves 125% in the pilot window' (Wait-Config 'contentScale = "125"')
    Start-Sleep -Milliseconds 800
    $null = Focus-Named (Name-Pattern $silverName)
    Press-Key 0x20
    Check 'Space on a Device color option saves the silver colour in the pilot window' (Wait-Config 'earbudsColor = "silver"')
    $null = Focus-Named (Name-Pattern $asThemeName)
    Press-Key 0x0D
    $cleared = $false
    for ($attempt = 0; $attempt -lt 40; $attempt++) {
        if (-not ((Get-Content -LiteralPath $settingsConfig -Raw) -match 'earbudsColor')) { $cleared = $true; break }
        Start-Sleep -Milliseconds 250
    }
    Check 'Enter on the theme-following Device color option clears the chosen colour in the pilot window' $cleared
}

try {
    $env:OPENSCL4_CONFIG_DIR = $configDirectory
    $env:SLINT_BACKEND = 'winit-software'
    if ($ReleaseWindow) {
        $env:OPENSCL4_PILOT_TEST_OPENER = 'virtual'
        $process = Start-Process -FilePath $ExePath -PassThru
    } elseif ($PilotSettings) {
        # The focus-ring pass reads the app's own appearance settings, which need no device session: the window starts
        # on its fresh configuration's library and navigates to Settings on the keyboard.
        $process = Start-Process -FilePath $ExePath -ArgumentList '--desktop-pilot' -PassThru
    } else {
        # The debug-only seam: one saved Liberty 4 Pro record is added to the existing catalog and every entry answers
        # as the virtual responder of its own model, so the saved-record card path runs without Bluetooth.
        $env:OPENSCL4_PILOT_TEST_OPENER = 'virtual'
        # The Add dialog's platform discovery: one synthetic paired device for the chosen model, so the existing dialog
        # writes a real record through the release client's catalog path without Bluetooth. The value names one model
        # code whose discovery answers the typed not-found failure instead, so the dialog's translated failure state is
        # driven too; every other model still gets the synthetic paired device.
        $env:OPENSCL4_PILOT_TEST_DISCOVERY = 'A3005'
        # The diagnostics export uses this path instead of a save dialog the scenario could not drive.
        # The seam is given a file name, not an absolute path: the window's result row (and so the committed
        # screenshot and UIA log) shows no machine path, and the archive is written to the process working directory,
        # the repository.
        $env:OPENSCL4_PILOT_TEST_EXPORT_PATH = "diagnostics-$Language.zip"
        # The diagnostics page's issue button records its prefilled URL here instead of opening a browser the scenario
        # cannot inspect; the file's contents prove the URL carries no address, serial number or user note.
        $env:OPENSCL4_PILOT_TEST_OPEN_URI_PATH = "diagnostics-issue-$Language.txt"
        # The Equalizer page's profile import and export use these files instead of the platform dialogs the scenario
        # cannot drive; the library phase writes the import file before it starts its own process.
        $env:OPENSCL4_PILOT_TEST_PROFILE_IMPORT_PATH = $profileImportName
        $env:OPENSCL4_PILOT_TEST_PROFILE_EXPORT_PATH = $profileExportName
        $process = Start-Process -FilePath $ExePath -ArgumentList '--desktop-pilot' -PassThru
    }
    $handle = Initialize-AppWindow $process.Id
    $window = [System.Windows.Automation.AutomationElement]::FromHandle($handle)
    if ($ReleaseWindow) {
        # The release-window scenario ends through the same verdict and evidence code as the pilot run; `exit` lets
        # the finally block write the checks, the UIA log and the screenshots before the process leaves.
        Invoke-ReleaseWindowScenario
        Complete-Run
        if ($failures.Count -gt 0) { Write-Output ('FAILED: ' + ($failures -join '; ')); exit 1 }
        Write-Output "PASSED: $($checks.Count) checks; evidence in $OutDir"
        exit 0
    }
    if ($PilotSettings) {
        # The pilot window's own focus-ring pass (#354): the same shared Settings page through the modular backend.
        Invoke-PilotSettingsRingScenario
        Complete-Run
        if ($failures.Count -gt 0) { Write-Output ('FAILED: ' + ($failures -join '; ')); exit 1 }
        Write-Output "PASSED: $($checks.Count) checks; evidence in $OutDir"
        exit 0
    }
    # The pilot phases below re-find the one window they drive, by the process they started.
    function Find-Window { return Find-AppWindow $process.Id }

    $openName = if ($Language -eq 'ru') { 'Открыть' } else { 'Open' }
    $addName = if ($Language -eq 'ru') { 'Добавить устройство' } else { 'Add device' }
    $forgetName = if ($Language -eq 'ru') { 'Забыть устройство' } else { 'Forget device' }
    $connectName = if ($Language -eq 'ru') { 'Подключить' } else { 'Connect' }
    $connectAgainName = if ($Language -eq 'ru') { 'Подключить снова' } else { 'Connect again' }
    $cancelName = if ($Language -eq 'ru') { 'Отменить' } else { 'Cancel' }
    $connectedLabel = if ($Language -eq 'ru') { 'Подключено' } else { 'Connected' }
    $disconnectedLabel = if ($Language -eq 'ru') { 'Отключено' } else { 'Disconnected' }
    $savedNotConnected = if ($Language -eq 'ru') { 'Сохранённое устройство · Не подключено' } else { 'Saved device · Not connected' }
    $demoNotConnected = if ($Language -eq 'ru') { 'Демоустройство · Не подключено' } else { 'Demo device · Not connected' }
    $addTitle = if ($Language -eq 'ru') { 'Найдём вашу модель.' } else { 'Find your model.' }
    $addReady = if ($Language -eq 'ru') { 'Подключим наушники?' } else { 'Ready to connect your headphones?' }
    $pairedTitle = if ($Language -eq 'ru') { 'Сопряжённые устройства' } else { 'Paired devices' }
    # The Add dialog's typed discovery failure, as the dialog draws it: its own lead-in plus the model's catalog
    # message (#319). Both parts are translated here, so the check fails on an untranslated model phrase.
    $addFailed = if ($Language -eq 'ru') { 'Ошибка добавления устройства. Устройство не найдено. Проверьте, что оно включено и находится рядом.' } else { 'Could not add the device. The device was not found. Make sure it is turned on and nearby.' }
    $demoModeName = if ($Language -eq 'ru') { 'Деморежим' } else { 'Demo mode' }
    $closeName = if ($Language -eq 'ru') { 'Закрыть' } else { 'Close' }
    $forgetTitle = if ($Language -eq 'ru') { 'Забыть ' } else { 'Forget ' }
    $forgetDescription = if ($Language -eq 'ru') { 'Устройство пропадёт из списка' } else { 'The device leaves this list' }
    $forgetConfirmName = if ($Language -eq 'ru') { 'Забыть' } else { 'Forget' }
    $spaceOnePro = 'Space One Pro'
    # A model the substituted discovery still answers with a synthetic paired device, so the dialog can reach its
    # paired-device step and have that discovery abandoned; the product name is the same in both languages.
    $cancelledModel = 'Life Q35'
    $firmware = '04\.29 / 04\.29 / 01\.58'
    # The page is ready when its confirmed connection appears, not after a fixed sleep.
    $null = Wait-Tree-Condition {
        param($tree)
        $tree -match [regex]::Escape("Text name='$connectedLabel'")
    } 25
    $devices = Dump-Tree 'My devices page'
    Save-Screenshot 'devices'
    Check 'the connected Liberty 4 Pro card offers Open' (($devices -match "Button name='$openName'") -and ($devices -match 'Liberty 4 Pro'))
    Check 'the card shows the confirmed firmware' ($devices -match $firmware)
    Check 'the saved record from the existing catalog is offered next to the virtual device' ($devices -match [regex]::Escape($savedNotConnected))
    Check 'the saved record offers the Connect action the pilot installs' ($devices -match [regex]::Escape("Button name='$connectName'"))
    # #301: the device page's Add and Forget actions are installed. Only a saved record is in the app's catalog, so
    # the virtual demo entry's card offers no Forget; the saved record's card does.
    $forgetButtons = @(Find-Pattern-Elements "^$forgetName$" ([System.Windows.Automation.InvokePattern]::Pattern))
    Check 'the Add device action is offered on My devices' (($devices -match "Button name='$addName'") -and ($devices -match [regex]::Escape($addName)))
    Check 'only saved records offer the Forget action, not the virtual demo entry' ($forgetButtons.Count -eq 3)
    Check 'the pilot offers no Cancel action while nothing is being opened' (-not ($devices -match [regex]::Escape("Button name='$cancelName'")))
    # The saved record opens through the existing card and the test opener: the same window shows the saved card as
    # the live one with its confirmed firmware, the previous virtual session is gone, and one process stays.
    Check 'Connect can be focused with the keyboard' (Focus-Named "^$connectName$")
    Press-Key 0x0D
    $connectedCondition = {
        param($tree)
        ($tree -match [regex]::Escape("Text name='$connectedLabel'")) -and
        ($tree -notmatch [regex]::Escape($savedNotConnected)) -and
        ($tree -match $firmware) -and
        ($tree -match [regex]::Escape($demoNotConnected))
    }.GetNewClosure()
    $devicesConnected = Wait-Tree-Condition $connectedCondition
    $devicesAfterConnect = Dump-Tree 'My devices page after connecting the saved record'
    Save-Screenshot 'devices-saved-connected'
    Check 'the saved record connects through the existing catalog and the test opener' ($devicesConnected -match [regex]::Escape("Text name='$connectedLabel'"))
    Check 'the connected saved card shows its confirmed firmware' ($devicesAfterConnect -match $firmware)
    Check 'the virtual device card now offers Connect again' ($devicesAfterConnect -match [regex]::Escape("Button name='$connectName'"))
    Check 'the saved-record switch kept the one window and process' (($null -ne (Find-Window)) -and (-not $process.HasExited))

    Check 'Open can be focused with the keyboard' (Focus-Named "^$openName$")
    Press-Key 0x0D
    $null = Wait-Tree 'Edit device screen|Изменить главный экран'
    $overview = Dump-Tree 'Overview page'
    Save-Screenshot 'overview'
    $settingsName = if ($Language -eq 'ru') { 'Настройки' } else { 'Settings' }
    $editName = if ($Language -eq 'ru') { 'Изменить главный экран' } else { 'Edit device screen' }
    $customizeName = if ($Language -eq 'ru') { 'Настроить' } else { 'Customize' }
    Check 'the Overview page shows the confirmed model and firmware' (($overview -match 'Liberty 4 Pro') -and ($overview -match '04\.29 / 04\.29 / 01\.58'))
    Check 'the Overview page shows the confirmed batteries' (($overview -match "Text name='96%'") -and ($overview -match "Text name='98%'") -and ($overview -match "Text name='100%'"))
    Check 'the existing 1-11 sound-mode scale is shown with the confirmed position' (($overview -match 'Slider') -and ((Slider-Value 'Sound mode|Режим звука') -eq 11))
    $normalLabel = if ($Language -eq 'ru') { 'Обычный' } else { 'Normal' }
    $transparencyLabel = if ($Language -eq 'ru') { 'Прозрачность' } else { 'Transparency' }
    $noiseLabel = if ($Language -eq 'ru') { 'Шумоподавление' } else { 'Noise canceling' }
    $noiseStrength = if ($Language -eq 'ru') { 'Шумоподавление, сила 5' } else { 'Noise canceling, strength 5' }
    Check 'the confirmed Noise canceling position is named above the scale' ($overview -match [regex]::Escape("Text name='$noiseStrength'"))
    Check 'the scale shows its localized mode labels' (($overview -match [regex]::Escape("Text name='$normalLabel'")) -and ($overview -match [regex]::Escape("Text name='$transparencyLabel'")) -and ($overview -match [regex]::Escape("Text name='$noiseLabel'")))
    Check 'the connected device page offers no Connect action' (-not ($overview -match [regex]::Escape("Button name='$connectName'")))
    Check 'the connected device page offers no Connect again action' (-not ($overview -match [regex]::Escape("Button name='$connectAgainName'")))
    Check 'the connected device page offers no Cancel action' (-not ($overview -match [regex]::Escape("Button name='$cancelName'")))
    Check 'the wired Edit device screen action is offered' ($overview -match [regex]::Escape($editName))
    # The shortcut follows the page the backend fills: the device pages published from the catalog and the Equalizer
    # page keep their link, while the sound-mode block's unfilled page keeps it hidden. The per-block wiring is
    # asserted by the Rust tests; this run shows the wired paths exist in the window. This configuration keeps the
    # default (Standard) home-screen layout, which hides the quick-presets block; the library phase below starts on
    # the Full layout and drives that block's own "All presets" shortcut.
    Check 'the wired Customize shortcuts are offered' ($overview -match [regex]::Escape("name='$customizeName'"))
    Check 'the wired Settings page is offered in the sidebar' ($overview -match [regex]::Escape("TabItem name='$settingsName'"))

    Check 'the scale slider can be focused with the keyboard' (Focus-Slider 'Sound mode|Режим звука')
    Press-Key 0x25 5
    $normalConfirmed = Wait-Slider 'Sound mode|Режим звука' 6
    $afterDown = Dump-Tree 'after Left five times'
    Check 'the confirmed snapshot reports the Normal position after the keyboard change' ($normalConfirmed -and ((Slider-Value 'Sound mode|Режим звука') -eq 6))
    Check 'the confirmed Normal mode is named above the scale' ($afterDown -match [regex]::Escape("Text name='$normalLabel'"))
    Check 'the scale keeps its other mode labels after the change' (($afterDown -match [regex]::Escape("Text name='$transparencyLabel'")) -and ($afterDown -match [regex]::Escape("Text name='$noiseLabel'")))
    Save-Screenshot 'mode-changed'
    Press-Key 0x27 5
    Check 'the previous noise-canceling position is confirmed again' (Wait-Slider 'Sound mode|Режим звука' 11)
    $restoredMode = Dump-Tree 'after restoring the noise-canceling position'
    Check 'the confirmed noise-canceling position is named again' ($restoredMode -match [regex]::Escape("Text name='$noiseStrength'"))

    # The same slider sets a value through the accessibility tree, with the same step and bound as dragging: 6.4
    # snaps to the whole step 6, and a request above the range is bounded by the maximum 11. The values are read
    # after the pending-settle window, so only a request the device confirmed can pass. The keyboard restore above
    # has to be confirmed first, or the next write can meet it in the session and be refused.
    Start-Sleep -Seconds 6
    Check 'the keyboard restore is confirmed before the accessibility request' ((Slider-Value 'Sound mode|Режим звука') -eq 11)
    Check 'the scale slider can be set through the accessibility tree' (Set-Slider-Value 'Sound mode|Режим звука' 6.4)
    $steppedSet = Wait-Slider 'Sound mode|Режим звука' 6
    Start-Sleep -Seconds 6
    Check 'the accessibility request sets the value on the dragging step and the device confirms it' ($steppedSet -and ((Slider-Value 'Sound mode|Режим звука') -eq 6))
    $steppedMode = Dump-Tree 'after setting the sound mode through the accessibility tree'
    Check 'the confirmed Normal mode follows the accessibility request' (($steppedMode -match [regex]::Escape("Text name='$normalLabel'")) -and -not ($steppedMode -match [regex]::Escape("Text name='$noiseStrength'")))
    Check 'a request above the range can be sent through the accessibility tree' (Set-Slider-Value 'Sound mode|Режим звука' 99)
    $boundedSet = Wait-Slider 'Sound mode|Режим звука' 11
    Start-Sleep -Seconds 6
    Check 'the maximum bounds the accessibility request and the device confirms it' ($boundedSet -and ((Slider-Value 'Sound mode|Режим звука') -eq 11))
    $boundedMode = Dump-Tree 'after the bounded accessibility request'
    Check 'the confirmed noise-canceling mode follows the bounded request' ($boundedMode -match [regex]::Escape("Text name='$noiseStrength'"))

    # --- the Equalizer page: the same window's page, keyboard focus and a confirmed read-back ---
    $eqName = if ($Language -eq 'ru') { 'Эквалайзер' } else { 'Equalizer' }
    $bandsTitle = if ($Language -eq 'ru') { 'Полосы эквалайзера: 8' } else { 'Equalizer bands: 8' }
    $rangeTitle = if ($Language -eq 'ru') { 'Значения в децибелах' } else { 'Values in decibels' }
    $ownSettings = if ($Language -eq 'ru') { 'Свои настройки' } else { 'Your own settings' }
    $myProfiles = if ($Language -eq 'ru') { 'Мои профили' } else { 'My profiles' }
    $saveProfile = if ($Language -eq 'ru') { 'Сохранить профиль' } else { 'Save profile' }
    $resetName = if ($Language -eq 'ru') { 'Сбросить' } else { 'Reset' }
    Check 'the sidebar offers the confirmed Equalizer page' ($null -ne (Find-Element "^$eqName$"))
    Check 'the Equalizer entry can be focused with the keyboard' (Focus-Named "^$eqName$")
    Press-Key 0x20
    $null = Wait-Tree 'Equalizer bands|Полосы эквалайзера'
    $equalizer = Dump-Tree 'Equalizer page'
    Save-Screenshot 'equalizer'
    Check 'the Equalizer page shows the confirmed eight visible bands' ($equalizer -match [regex]::Escape($bandsTitle))
    $expectedRange = if ($Language -eq 'ru') { '−12,0 до +13,4' } else { '−12.0 to +13.4' }
    Check 'the page shows the core equalizer range, not a hardcoded one' (($equalizer -match [regex]::Escape($rangeTitle)) -and ($equalizer -match [regex]::Escape($expectedRange)))
    Check 'the page names the edited curve as the user-defined one' ($equalizer -match [regex]::Escape($ownSettings))
    Check 'the eight confirmed bands are accessible sliders' (($equalizer -match "Slider name='") -and ($equalizer -match 'Hz|Гц'))
    Check 'the wired Reset action is offered' ($equalizer -match [regex]::Escape($resetName))
    Check 'the wired saved-profile panel is offered from the versioned library' ($equalizer -match [regex]::Escape($myProfiles))
    Check 'the wired Save profile action is offered' ($equalizer -match [regex]::Escape($saveProfile))

    # Tab from the sidebar into the page: the existing BandSlider FocusScope takes focus, arrows write the live value.
    $bandName = if ($Language -eq 'ru') { 'Гц|кГц' } else { 'Hz|kHz' }
    $focusedBand = Tab-Until-Slider $bandName
    if ($null -eq $focusedBand) {
        $focused = Focused-Element
        $log.Add("focused after the Tab pass to a band slider: " + $(if ($null -ne $focused) { $focused.Current.Name } else { '<none>' }))
    }
    Check 'Tab reaches a band slider from the sidebar' ($null -ne $focusedBand)
    if ($null -ne $focusedBand) {
        $bandLabel = $focusedBand.Current.Name
        Save-Screenshot 'equalizer-band'
        # The band field shows the value in the window's language; one arrow step is one device unit, a tenth of a dB.
        $initial = Parse-Value (Field-Text $bandLabel)
        Check "the focused band $bandLabel shows a confirmed value" ($null -ne $initial)
        $stepKey = 0x28
        $change = -0.2
        if ($null -ne $initial -and $initial -le -11.5) { $stepKey = 0x26; $change = 0.2 }
        if ($null -eq $initial) { $initial = 0 }
        $target = [math]::Round($initial + $change, 1)
        Press-Key $stepKey 2
        $moved = Wait-Field-Value $bandLabel $target 12
        $afterMove = Dump-Tree "after the equalizer arrow keys on $bandLabel"
        Save-Screenshot 'equalizer-key'
        Check "the band $bandLabel reports the requested value $target after the live write" $moved
        Start-Sleep -Seconds 6
        $settled = Parse-Value (Field-Text $bandLabel)
        Check 'the value is unchanged after the pending-settle window, so it came from the confirmed snapshot' ($null -ne $settled -and [math]::Abs($settled - $target) -lt 0.01)
        $restoreKey = if ($stepKey -eq 0x28) { 0x26 } else { 0x28 }
        Press-Key $restoreKey 2
        # The value right after the keys is only the pending request. The restore is checked after the same settle
        # window as the change, so only a value the device confirmed can pass.
        $restoredEcho = Wait-Field-Value $bandLabel $initial 12
        Start-Sleep -Seconds 8
        $restored = Parse-Value (Field-Text $bandLabel)
        Check 'the restored band value is confirmed again' ($restoredEcho -and $null -ne $restored -and [math]::Abs($restored - $initial) -lt 0.01)
        Save-Screenshot 'equalizer-restored'
    }

    # --- #358: the sidebar's SOUND and DEVICE layout is the release window's ---
    $soundGroup = if ($Language -eq 'ru') { 'ЗВУК' } else { 'SOUND' }
    $deviceGroup = if ($Language -eq 'ru') { 'УСТРОЙСТВО' } else { 'DEVICE' }
    $soundModeName = if ($Language -eq 'ru') { 'Режим звука' } else { 'Sound mode' }
    $effectsName = if ($Language -eq 'ru') { 'Звук и эффекты' } else { 'Sound and effects' }
    $presetsName = if ($Language -eq 'ru') { 'Быстрые пресеты' } else { 'Quick presets' }
    $controlsName = if ($Language -eq 'ru') { 'Управление' } else { 'Controls' }
    $comfortName = if ($Language -eq 'ru') { 'Комфорт' } else { 'Comfort' }
    $powerName = if ($Language -eq 'ru') { 'Питание и подсказки' } else { 'Power and prompts' }
    $connectionsName = if ($Language -eq 'ru') { 'Подключения' } else { 'Connections' }
    $caseName = if ($Language -eq 'ru') { 'Кейс' } else { 'Case' }
    $aboutName = if ($Language -eq 'ru') { 'Об устройстве' } else { 'About the device' }
    $sidebarTree = Read-Tree
    Check 'the pilot sidebar groups Sound mode, Equalizer, Sound and effects and Quick presets under SOUND (#358)' (
        Sidebar-In-Order $sidebarTree @(
            "Text name='$soundGroup'",
            "TabItem name='$soundModeName'",
            "TabItem name='$eqName'",
            "TabItem name='$effectsName'",
            "TabItem name='$presetsName'",
            "Text name='$deviceGroup'"
        ))
    Check 'the pilot sidebar groups Controls, Comfort, Power and prompts, Connections, Case and About under DEVICE (#358)' (
        Sidebar-In-Order $sidebarTree @(
            "Text name='$deviceGroup'",
            "TabItem name='$controlsName'",
            "TabItem name='$comfortName'",
            "TabItem name='$powerName'",
            "TabItem name='$connectionsName'",
            "TabItem name='$caseName'",
            "TabItem name='$aboutName'"
        ))
    Check 'the pilot sidebar offers Quick presets in SOUND' ($null -ne (Find-Element "^$([regex]::Escape($presetsName))$"))
    Check 'the Quick presets entry is a sidebar navigation' (Focus-Named "^$([regex]::Escape($presetsName))$")
    Press-Key 0x20
    $createPresetName = if ($Language -eq 'ru') { 'Создать пресет' } else { 'Create preset' }
    $sidebarPresets = Wait-Tree ([regex]::Escape($createPresetName)) 20
    Check 'the sidebar opens the Quick presets page (#358)' (($sidebarPresets -match [regex]::Escape($presetsName)) -and ($sidebarPresets -match [regex]::Escape($createPresetName)))
    Save-Screenshot 'sidebar-quick-presets'

    # --- the wired device settings pages, in the same window and on the same one session ---
    $pageText = @{
        controls = @{ title = 'Управление|Controls'; marker = 'Однократное нажатие|Single press' }
        connections = @{ title = 'Подключения|Connections'; marker = 'Двойные подключения|Подключение к двум устройствам|Dual Connections' }
        case = @{ title = 'Кейс|Case'; marker = 'Язык кейса|Case Language' }
        effects = @{ title = 'Звук и эффекты|Sound and effects'; marker = 'LDAC' }
        comfort = @{ title = 'Комфорт|Comfort'; marker = 'Безопасный уровень громкости|Limit High Volume' }
        power = @{ title = 'Питание и подсказки|Power and prompts'; marker = 'Автовыключение|Auto Power Off' }
        about = @{ title = 'Об устройстве|About the device'; marker = 'Версия прошивки|Firmware Version' }
    }
    $leftSide = if ($Language -eq 'ru') { 'Левый наушник' } else { 'Left earbud' }
    $rightSide = if ($Language -eq 'ru') { 'Правый наушник' } else { 'Right earbud' }
    $volumeUp = if ($Language -eq 'ru') { 'Увеличить громкость' } else { 'Volume up' }
    $reset = if ($Language -eq 'ru') { 'Сбросить' } else { 'Reset' }
    $features = if ($Language -eq 'ru') { @('Атмосферное давление', 'Дистанционное управление камерой', 'Поиск устройства') } else { @('Atmospheric', 'Remote Camera', 'Find Device') }
    $sources = if ($Language -eq 'ru') { 'Наушники не сообщили о сопряжённых устройствах|Устройство ' } else { 'No paired devices reported|Device ' }
    $diagnostics = if ($Language -eq 'ru') { 'Диагностика' } else { 'Diagnostics' }
    $wearing = if ($Language -eq 'ru') { 'Обнаружение наушника в ухе' } else { 'Wearing Detection' }
    $easyChat = if ($Language -eq 'ru') { 'Быстрый разговор' } else { 'Easy Chat' }
    $leak = if ($Language -eq 'ru') { 'Компенсация утечки звука' } else { 'Sound Leak Compensation' }
    $lowBattery = if ($Language -eq 'ru') { 'Уведомление о низком заряде' } else { 'Low Battery Prompt' }
    $caseStatus = if ($Language -eq 'ru') { 'Версия прошивки кейса' } else { 'Case Firmware Version' }
    $spatial = if ($Language -eq 'ru') { 'Пространственный звук' } else { 'Spatial Audio' }
    foreach ($name in @('controls', 'connections', 'case', 'effects', 'comfort', 'power', 'about')) {
        $page = $pageText[$name]
        Check "the sidebar offers the wired $name page" ($null -ne (Find-Element "^($($page.title))$"))
        Check "the $name page entry can be focused with the keyboard" (Focus-Named "^($($page.title))$")
        Press-Key 0x20
        $tree = Wait-Tree $page.marker
        Check "the $name page shows its confirmed rows" ($tree -match $page.marker)
        Save-Screenshot $name
        if ($name -eq 'controls') {
            Check 'the Controls page offers the earbud side choice' (($tree -match [regex]::Escape($leftSide)) -and ($tree -match [regex]::Escape($rightSide)))
            Check 'the Controls page lists a gesture action from the shared action table' ($tree -match [regex]::Escape($volumeUp))
            Check 'the Controls page offers the acknowledged button reset' ($tree -match [regex]::Escape($reset))
            $sideStates = @(Toggle-States @($leftSide, $rightSide))
            Check 'the earbud-side segmented choice announces the selected side' (($sideStates -join ',') -eq 'On,Off')
        }
        if (@('case', 'effects', 'comfort', 'power') -contains $name) {
            # The row is a flow: its switch stays beside its label inside the window, so a wrapped translation does
            # not push the action out of the row.
            $rowFlow = Row-Flow-Violations
            Check "the $name page settings rows keep their actions beside their labels inside the window" ($rowFlow -eq '')
            if ($rowFlow -ne '') { $log.Add("row flow problems on the ${name} page: $rowFlow") }
        }
        if ($name -eq 'connections') {
            Check 'the Connections page lists the remembered sources row' ($tree -match $sources)
        }
        if ($name -eq 'case') {
            foreach ($feature in $features) {
                Check "the Case page shows the $feature toggle" ($tree -match [regex]::Escape($feature))
            }
            $languageNames = if ($Language -eq 'ru') { @('Японский', 'Английский', 'Китайский') } else { @('Japanese', 'English', 'Chinese') }
            Check 'the Case page names the current prompt language' (($tree -match [regex]::Escape($languageNames[0])) -or ($tree -match [regex]::Escape($languageNames[1])) -or ($tree -match [regex]::Escape($languageNames[2])))
        }
        if ($name -eq 'effects') {
            Check 'the Sound and effects page shows the confirmed spatial-audio controls' ($tree -match [regex]::Escape($spatial))
        }
        if ($name -eq 'case') {
            Check 'the Case page shows the case status read back from the device' ($tree -match [regex]::Escape($caseStatus))
        }
        if ($name -eq 'comfort') {
            foreach ($comfortRow in @($wearing, $easyChat, $leak)) {
                Check "the Comfort page shows the $comfortRow row" ($tree -match [regex]::Escape($comfortRow))
            }
        }
        if ($name -eq 'power') {
            Check 'the Power page shows the low battery prompt row' ($tree -match [regex]::Escape($lowBattery))
        }
        if ($name -eq 'about') {
            # The About page's read-only information rows (#372). Each check quotes the
            # label together with its value in the accessibility tree, so the page's own
            # row is proven instead of a word that also appears in the sidebar or a badge.
            $log.Add('=== About the device: accessibility rows ===')
            $log.Add($tree)
            $infoRow = {
                param([string]$label, [string]$value)
                "Text name='" + [regex]::Escape($label) + "'\r?\nText name='" + [regex]::Escape($value) + "'"
            }
            $firmwareLabel = if ($Language -eq 'ru') { 'Версия прошивки' } else { 'Firmware Version' }
            Check 'the About page shows the confirmed firmware row' ($tree -match (& $infoRow $firmwareLabel '04.29 / 04.29 / 01.58'))
            $chargingLeft = if ($Language -eq 'ru') { 'Заряжается (левый)' } else { 'Is Charging (Left)' }
            $chargingRight = if ($Language -eq 'ru') { 'Заряжается (правый)' } else { 'Is Charging (Right)' }
            $notCharging = if ($Language -eq 'ru') { 'Не заряжается' } else { 'Not Charging' }
            $twsStatusLabel = if ($Language -eq 'ru') { 'Состояние соединения TWS' } else { 'True Wireless (TWS) Status' }
            $connected = if ($Language -eq 'ru') { 'Подключено' } else { 'Connected' }
            $hostLabel = if ($Language -eq 'ru') { 'Ведущий наушник' } else { 'Host Device' }
            $hostRight = if ($Language -eq 'ru') { 'Правый' } else { 'Right' }
            Check 'the About page shows the confirmed per-earbud charging rows (#372)' (
                (($tree -match (& $infoRow $chargingLeft $notCharging)) -and
                 ($tree -match (& $infoRow $chargingRight $notCharging))))
            Check 'the About page shows the confirmed TWS status and host device (#372)' (
                (($tree -match (& $infoRow $twsStatusLabel $connected)) -and
                 ($tree -match (& $infoRow $hostLabel $hostRight))))
            Check 'the About page no longer carries the diagnostics panel' ((-not ($tree -match 'Запись кадров|Capture frames')) -and (-not ($tree -match 'Экспорт|Export')))
        }
    }

    # --- the diagnostics page (#320): three read-only probes, the review, the local archive and the prefilled issue ---
    $settingsPage = if ($Language -eq 'ru') { 'Настройки' } else { 'Settings' }
    $openDiagnostics = if ($Language -eq 'ru') { 'Открыть диагностику' } else { 'Open diagnostics' }
    $copyLogs = if ($Language -eq 'ru') { 'Скопировать логи' } else { 'Copy logs' }
    $copied = if ($Language -eq 'ru') { 'Скопировано' } else { 'Copied' }
    $startCapture = if ($Language -eq 'ru') { 'Начать запись' } else { 'Start capture' }
    $cancel = if ($Language -eq 'ru') { 'Отменить' } else { 'Cancel' }
    $probeProgress = if ($Language -eq 'ru') { 'из 3 проб' } else { 'of 3 probes' }
    $probeNames = if ($Language -eq 'ru') { @('Состояние', 'Заряд', 'Зарядка') } else { @('State', 'Battery', 'Charging') }
    $doneWord = if ($Language -eq 'ru') { 'Готово' } else { 'Done' }
    $noAnswer = if ($Language -eq 'ru') { 'Нет ответа' } else { 'No answer' }
    $noteLabel = if ($Language -eq 'ru') { 'Заметка (необязательно)' } else { 'Note (optional)' }
    $noteWarning = if ($Language -eq 'ru') { 'Не вводите серийный номер' } else { 'Do not enter a serial number' }
    $saveZip = if ($Language -eq 'ru') { 'Сохранить ZIP' } else { 'Save ZIP' }
    $openIssue = if ($Language -eq 'ru') { 'Открыть issue на GitHub' } else { 'Open GitHub issue' }
    $archiveSaved = if ($Language -eq 'ru') { 'Архив сохранён' } else { 'The archive is saved.' }
    $overviewName = if ($Language -eq 'ru') { 'Обзор' } else { 'Overview' }
    $exportPath = Join-Path (Get-Location) $env:OPENSCL4_PILOT_TEST_EXPORT_PATH
    if (Test-Path $exportPath) { Remove-Item -Force $exportPath }
    $issuePath = Join-Path (Get-Location) $env:OPENSCL4_PILOT_TEST_OPEN_URI_PATH
    if (Test-Path $issuePath) { Remove-Item -Force $issuePath }

    # The modular Settings page no longer carries the old diagnostics panel: it has one compact way into the page.
    Check 'the sidebar Settings entry can be focused' (Focus-Named "^$settingsPage$")
    Press-Key 0x20
    $settingsTree = Wait-Tree ([regex]::Escape($openDiagnostics))
    Check 'the modular Settings page offers the diagnostics page' ($settingsTree -match [regex]::Escape($openDiagnostics))
    Check 'the modular Settings page has no second diagnostics panel with its own actions' (-not ($settingsTree -match [regex]::Escape($copyLogs)))
    Check 'the Settings row opens the diagnostics page' (Invoke-Named "^$([regex]::Escape($openDiagnostics))$")

    # The device step: what is collected, that nothing is sent automatically, and the one action.
    $pageTree = Scroll-Until-Tree ([regex]::Escape($startCapture))
    Check 'the diagnostics page names itself and starts at the device step' (($pageTree -match [regex]::Escape($diagnostics)) -and ($pageTree -match [regex]::Escape($startCapture)))
    Check 'the diagnostics page says the archive stays on this computer' ($pageTree -match 'этом компьютере|this computer')
    Check 'the device card names the confirmed model' ($pageTree -match '3954')
    # The diagnostics phase runs on the saved record; the demo marker belongs to the virtual demo entry, so the page
    # must not claim the saved record's readings are simulated.
    Check 'the saved record is not claimed as simulated on the diagnostics page' (-not ($pageTree -match 'Пример данных|Simulated device data'))
    Save-Screenshot 'diagnostics-device'

    Check 'the Start capture action can be focused with the keyboard' (Focus-Named "^$([regex]::Escape($startCapture))$")
    Press-Key 0x20
    $captureTree = Scroll-Until-Tree ([regex]::Escape($probeProgress))
    Check 'the capture step reports progress through the three fixed probes' ($captureTree -match [regex]::Escape($probeProgress))
    Check 'the capture step offers Cancel' ($captureTree -match [regex]::Escape($cancel))
    Save-Screenshot 'diagnostics-capture'

    # The review replaces the capture step once the run ends: Save ZIP exists only on the review, and the probe
    # rows are near the review's top, so the checks read the page from its top after the run finished.
    $null = Scroll-Until-Tree ([regex]::Escape($saveZip)) 30
    Scroll-Top
    $reviewTree = Dump-Tree 'the diagnostics review'
    Check 'the diagnostics page reaches its review step' (($reviewTree -match [regex]::Escape($probeNames[0])) -and ($reviewTree -match [regex]::Escape($probeNames[1])))
    Check 'the review lists the three probes of the fixed catalog' (($reviewTree -match [regex]::Escape($probeNames[0])) -and ($reviewTree -match [regex]::Escape($probeNames[1])) -and ($reviewTree -match [regex]::Escape($probeNames[2])))
    Check 'the diagnostics page shows no device error banner' (-not ($reviewTree -match 'Повторить|Retry'))
    $unanswered = ([regex]::Matches($reviewTree, [regex]::Escape($noAnswer))).Count
    Check 'the two silent probes are reported as unanswered instead of invented data' ($unanswered -ge 2)
    $succeeded = if ($Language -eq 'ru') { 'Успешно' } else { 'Succeeded' }
    $failed = if ($Language -eq 'ru') { 'Ошибка' } else { 'Failed' }
    Check 'the state probe is marked as a succeeded reading' (([regex]::Matches($reviewTree, [regex]::Escape($succeeded))).Count -ge 1)
    Check 'the unanswered probes are marked as failed readings' (([regex]::Matches($reviewTree, [regex]::Escape($failed))).Count -ge 2)
    Check 'the review warns before the user writes identifiers into the note' ((Scroll-Until-Tree $([regex]::Escape($noteWarning))) -match [regex]::Escape($noteWarning))
    Check 'the review explains what the archive contains' ((Scroll-Until-Tree 'манифест|manifest') -match 'манифест|manifest')

    # The optional note is user text; it is written only into the local manifest.
    $noteText = 'uia note'
    $null = Scroll-Until-Tree ([regex]::Escape($noteLabel))
    $noteEdit = Find-Edit-Named "^$([regex]::Escape($noteLabel))$"
    Check 'the review note field announces its accessible label' ($null -ne $noteEdit)
    if ($null -ne $noteEdit) {
        $notePattern = $null
        if ($noteEdit.TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern, [ref]$notePattern)) {
            $notePattern.SetValue($noteText)
            Start-Sleep -Milliseconds 400
            Check 'the review note accepts the user text' ($notePattern.Current.Value -eq $noteText)
        } else {
            Check 'the review note accepts the user text' $false
        }
    } else {
        Check 'the review note accepts the user text' $false
    }

    $reviewBottom = Scroll-Until-Tree ([regex]::Escape($saveZip))
    Check 'the review offers Save ZIP' ($reviewBottom -match [regex]::Escape($saveZip))
    Check 'the Save ZIP action can be invoked from the review' (Invoke-Named "^$([regex]::Escape($saveZip))$")
    $saveDeadline = (Get-Date).AddSeconds(20)
    while ((Get-Date) -lt $saveDeadline -and -not (Test-Path $exportPath)) { Start-Sleep -Milliseconds 250 }
    Check 'the diagnostics page wrote the chosen archive' (Test-Path $exportPath)
    $doneTree = Scroll-Until-Tree ([regex]::Escape($archiveSaved))
    Check 'the done step names the saved archive' ($doneTree -match [regex]::Escape((Split-Path -Leaf $exportPath)))
    Check 'the done step names the archive size' ($doneTree -match '\d+ (байт|bytes)')
    Save-Screenshot 'diagnostics-done'

    if (Test-Path $exportPath) {
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $archive = [System.IO.Compression.ZipFile]::OpenRead($exportPath)
        try {
            $entryNames = @($archive.Entries | ForEach-Object { $_.FullName })
            Check 'the archive has the report manifest, the frame records and the readme' (($entryNames -contains 'manifest.json') -and ($entryNames -contains 'frames.jsonl') -and ($entryNames -contains 'README.txt'))
            $archiveText = ''
            $manifestText = ''
            foreach ($entry in $archive.Entries) {
                $reader = New-Object System.IO.StreamReader($entry.Open())
                try {
                    $content = $reader.ReadToEnd()
                    $archiveText += $content
                    if ($entry.FullName -eq 'manifest.json') { $manifestText = $content }
                } finally { $reader.Dispose() }
            }
            # The archive is checked for the identifiers the UIA transport carries: the synthetic control address,
            # the saved record's name and the virtual responder's identity serial. The state-frame serial masking
            # itself is asserted by the headless A3027 probe test, whose captured state body carries a synthetic
            # serial; this run's captured frames are the probe reads, not the identity response with the serial.
            Check 'the archive carries no control address or saved device name' ((-not ($archiveText -match '00:00:00:00:00:01')) -and (-not ($archiveText -match 'Liberty 4 Pro · test')))
            Check 'the archive carries no serial-shaped identifier' ((-not ($archiveText -match 'A3954DEMO0000000')) -and (-not ($archiveText -match '3027TEST00000000')))
            $log.Add("archive bytes: " + (Get-Item $exportPath).Length)
            $manifest = $manifestText | ConvertFrom-Json
            Check 'the manifest is the typed probe report' (($manifest.schema -eq 2) -and ($manifest.probeCount -eq 3) -and ($manifest.model -eq 'A3954'))
            Check 'the manifest carries the typed probe statuses instead of invented values' (($manifest.probes[0].status -eq 'ok') -and ($manifest.probes[1].status -eq 'timeout') -and ($manifest.probes[2].status -eq 'timeout'))
            Check 'the manifest carries the review note' ($manifest.note -eq $noteText)
            Check 'the manifest keeps the redaction flags' (($manifest.redaction.serials -eq $true) -and ($manifest.redaction.addresses -eq $true) -and ($manifest.redaction.unreviewedResponses -eq $true))
            Check 'the archive carries the captured frames' ($manifest.frameCount -gt 0)
        } finally { $archive.Dispose() }
        Remove-Item -Force $exportPath -ErrorAction SilentlyContinue
    }

    # The prefilled issue is opened only by its button, and its URL is built from the model and probe statuses only.
    $null = Scroll-Until-Tree ([regex]::Escape($openIssue))
    Check 'the done step offers the prefilled GitHub issue' (Invoke-Named "^$([regex]::Escape($openIssue))$")
    $issueDeadline = (Get-Date).AddSeconds(10)
    while ((Get-Date) -lt $issueDeadline -and -not (Test-Path $issuePath)) { Start-Sleep -Milliseconds 250 }
    Check 'the issue button opened the prefilled URL' (Test-Path $issuePath)
    if (Test-Path $issuePath) {
        $issueUrl = (Get-Content -Raw $issuePath).Trim()
        Check 'the issue URL is prefilled from the model and the probe statuses' (($issueUrl -match 'github\.com/SckraT/OpenSCL4/issues/new') -and ($issueUrl -match 'A3954') -and ($issueUrl -match 'state'))
        Check 'the issue URL carries no control address, device name, serial or user note' ((-not ($issueUrl -match '00:00:00:00:00:01')) -and (-not ($issueUrl -match 'Liberty 4 Pro')) -and (-not ($issueUrl -match 'A3954DEMO0000000')) -and (-not ($issueUrl -match 'uia')))
        Remove-Item -Force $issuePath -ErrorAction SilentlyContinue
    }

    # Copy logs moved from the Settings panel to the diagnostics page; its button is in the page heading.
    Scroll-Top
    Check 'the diagnostics page offers Copy logs' (Invoke-Named "^$([regex]::Escape($copyLogs))$")
    Start-Sleep -Milliseconds 400
    $copiedTree = Dump-Tree 'the copied diagnostics logs'
    Check 'the Copy logs action confirms it copied the log entries' ($copiedTree -match [regex]::Escape($copied))

    # The Done button sits beside the issue button at the end of the done step.
    $null = Scroll-Until-Tree ([regex]::Escape($openIssue))
    Check 'the Done action returns to the device step' (Invoke-Named "^$([regex]::Escape($doneWord))$")
    $returnedTree = Scroll-Until-Tree ([regex]::Escape($startCapture))
    Check 'the diagnostics page starts over from the device step' ($returnedTree -match [regex]::Escape($startCapture))

    # The probes and the capture are read-only: after the run the confirmed device state is the one before it.
    Check 'the sidebar Overview entry can be focused after the diagnostics run' (Focus-Named "^$overviewName$")
    Press-Key 0x20
    $null = Wait-Tree "Slider name='Sound mode|Режим звука'"
    Check 'the diagnostics run left the confirmed device state unchanged' ((Slider-Value 'Sound mode|Режим звука') -eq 11)
    $myDevices = if ($Language -eq 'ru') { 'Мои устройства' } else { 'My devices' }
    Check 'the sidebar My devices entry can be focused' (Focus-Named "^$myDevices$")
    Press-Key 0x20
    $null = Wait-Tree "Button name='$openName'"
    $backToDevices = Dump-Tree 'keyboard navigation back to My devices'
    Check 'Space on the sidebar entry navigates to My devices' ($backToDevices -match "Button name='$openName'")
    $overviewName = if ($Language -eq 'ru') { 'Обзор' } else { 'Overview' }
    Check 'the sidebar Overview entry can be focused' (Focus-Named "^$overviewName$")
    Press-Key 0x20
    $null = Wait-Tree "Slider name='Sound mode|Режим звука'"
    $backToOverview = Dump-Tree 'keyboard navigation back to Overview'
    Check 'Enter on the sidebar entry navigates to Overview' ($backToOverview -match "Slider name='Sound mode|Режим звука'")

    # --- the app's own Settings page: wired to the same configuration, applied without a second session ---
    $appearance = if ($Language -eq 'ru') { 'Внешний вид' } else { 'Appearance' }
    $themeTitle = if ($Language -eq 'ru') { 'Тема' } else { 'Theme' }
    $followSystem = if ($Language -eq 'ru') { 'Как в системе' } else { 'Follow system' }
    $lightName = if ($Language -eq 'ru') { 'Светлая' } else { 'Light' }
    $darkName = if ($Language -eq 'ru') { 'Тёмная' } else { 'Dark' }
    $scaleTitle = if ($Language -eq 'ru') { 'Масштаб содержимого' } else { 'Content scale' }
    $paletteTitle = if ($Language -eq 'ru') { 'Палитра' } else { 'Palette' }
    $purpleName = if ($Language -eq 'ru') { 'Фиолетовая' } else { 'Purple' }
    $sageName = if ($Language -eq 'ru') { 'Шалфей' } else { 'Sage' }
    $roseName = if ($Language -eq 'ru') { 'Розовая' } else { 'Rose' }
    $trayTitle = if ($Language -eq 'ru') { 'Значок в области уведомлений' } else { 'Notification area icon' }
    $editHome = if ($Language -eq 'ru') { 'Изменить главный экран' } else { 'Edit home screen' }
    $layoutTitle = if ($Language -eq 'ru') { 'Ваш главный экран.' } else { 'Your device screen.' }
    $doneName = if ($Language -eq 'ru') { 'Готово' } else { 'Done' }
    $moveDownName = if ($Language -eq 'ru') { 'Переместить ниже' } else { 'Move down' }
    $readySets = if ($Language -eq 'ru') { 'Готовые наборы' } else { 'Ready-made sets' }
    # The layout editor's row names, the card titles: the same words the sidebar's device entries use.
    $layoutEffects = if ($Language -eq 'ru') { 'Звук и эффекты' } else { 'Sound and effects' }
    $layoutConnections = if ($Language -eq 'ru') { 'Подключения' } else { 'Connections' }
    $layoutCase = if ($Language -eq 'ru') { 'Кейс' } else { 'Case' }
    $tilesName = if ($Language -eq 'ru') { 'Плитки' } else { 'Tiles' }
    $batteryItem = if ($Language -eq 'ru') { 'Заряд' } else { 'Battery' }
    $quickPresetItem = if ($Language -eq 'ru') { 'Быстрые пресеты' } else { 'Quick presets' }
    $traySoundModeItem = if ($Language -eq 'ru') { 'Режим звука' } else { 'Sound mode' }
    $airplaneItem = if ($Language -eq 'ru') { 'Режим полёта' } else { 'Airplane Mode' }
    $settingsConfig = Join-Path $configDirectory 'openscl4-config.toml'
    $settingsLog = Join-Path $configDirectory 'logs/openscl4.log'
    $sessionEventsBefore = @(Get-Content -LiteralPath $settingsLog | Where-Object { $_ -match 'the pilot session (opened|closed)' })
    $settingsTreeBefore = Read-Tree
    Check 'the sidebar offers the wired Settings page' ($settingsTreeBefore -match [regex]::Escape("TabItem name='$settingsName'"))
    Check 'the Settings entry can be focused with the keyboard' (Focus-Named "^$settingsName$")
    Press-Key 0x20
    $settingsTree = Wait-Tree ([regex]::Escape($appearance))
    # The page keeps the sidebar's focus while its layout is built: let the focus chain settle before the keyboard
    # assertions, or the first Tab can land on the control the navigation just left.
    Start-Sleep -Seconds 1
    $null = Dump-Tree 'Settings page'
    Save-Screenshot 'settings'
    Check 'the Settings page shows the wired appearance panel' (($settingsTree -match [regex]::Escape($appearance)) -and ($settingsTree -match [regex]::Escape($themeTitle)) -and ($settingsTree -match [regex]::Escape($scaleTitle)) -and ($settingsTree -match [regex]::Escape($paletteTitle)))
    Check 'the theme choices have accessible names' (($settingsTree -match [regex]::Escape("Button name='$followSystem'")) -and ($settingsTree -match [regex]::Escape("Button name='$lightName'")) -and ($settingsTree -match [regex]::Escape("Button name='$darkName'")))
    # #345: the announced state matches the drawn one. The options of an enabled segmented choice are enabled in the
    # accessibility tree, and so is a button the connection enables; a control the connection disables is asserted
    # disabled later in the run, after the active record is forgotten.
    Check 'the segmented theme choice is announced enabled' (-not (($settingsTree -match [regex]::Escape("Button name='$followSystem' disabled")) -or ($settingsTree -match [regex]::Escape("Button name='$lightName' disabled")) -or ($settingsTree -match [regex]::Escape("Button name='$darkName' disabled"))))
    Check 'the connected home-screen action is announced enabled' (($settingsTree -match [regex]::Escape("Button name='$editHome'")) -and -not ($settingsTree -match [regex]::Escape("Button name='$editHome' disabled")))
    # A choice group also declares which option the window draws as chosen: exactly one option of the segmented
    # choice reports its checked state, and the same holds for the accent swatches. Both start on the fresh
    # configuration's defaults (the system theme and the purple accent).
    $themeStates = @(Toggle-States @($followSystem, $lightName, $darkName))
    Check 'the segmented theme choice announces the selected option' (($themeStates -join ',') -eq 'On,Off,Off')
    $paletteStates = @(Toggle-States @($purpleName, $sageName, $roseName))
    Check 'the accent swatches announce the selected palette' (($paletteStates -join ',') -eq 'On,Off,Off')
    Check 'the pilot offers no tiles/scale choice it does not answer' (-not ($settingsTree -match [regex]::Escape("Button name='$tilesName'")))

    # Tab from the sidebar's Settings entry into the page: the first control is the Theme choice.
    Press-Key 0x09
    $focusedTheme = Focused-Element
    if ($null -eq $focusedTheme -or $focusedTheme.Current.Name -ne $followSystem) {
        $log.Add("focused after Tab from Settings: " + $(if ($null -ne $focusedTheme) { $focusedTheme.Current.Name } else { '<none>' }))
    }
    Check 'Tab from the sidebar reaches the Theme choice' ($null -ne $focusedTheme -and $focusedTheme.Current.Name -eq $followSystem)
    Press-Key 0x09
    $focusedLight = Focused-Element
    Check 'Tab reaches the next theme option' ($null -ne $focusedLight -and $focusedLight.Current.Name -eq $lightName)
    Press-Key 0x20
    Check 'Space on the Theme choice saves the light theme' (Wait-Config 'theme = "light"')
    Press-Key 0x09
    Press-Key 0x20
    Save-Screenshot 'settings-dark'
    Check 'the next Theme option saves the dark theme' (Wait-Config 'theme = "dark"')
    # the content scale follows the theme options: 100%, 110%, 125%
    Press-Key 0x09 3
    Press-Key 0x20
    Check 'Space on the content scale saves 125%' (Wait-Config 'contentScale = "125"')
    # The 125 % choice folds the page into its one-column arrangement, which rebuilds the page's controls: the
    # keyboard focus the chain had is gone, so put it back on the chosen option before walking the chain further.
    Start-Sleep -Milliseconds 500
    Check 'the content scale choice can be focused after the page folds' (Focus-Named '^125%$')
    # the accent swatches follow the content scale: purple, sage, rose
    Press-Key 0x09 3
    Press-Key 0x20
    Check 'Space on an accent swatch saves the accent' (Wait-Config 'accent = "rose"')
    # the notification area icon follows the accent and the device colour choices
    Press-Key 0x09 6
    $focusedTray = Focused-Element
    Check 'Tab reaches the notification area choice' ($null -ne $focusedTray -and $focusedTray.Current.Name -eq $trayTitle)
    Press-Key 0x20
    Check 'Space turns the notification area icon on and saves it' (Wait-Config 'tray = true')
    $null = Wait-Tree-Condition { param($tree) $tree -match [regex]::Escape("Button name='$trayTitle' toggle=On") } 10
    $trayOnTree = Read-Tree
    Check 'the notification area icon Toggle publishes the enabled state with the icon on' ($trayOnTree -match [regex]::Escape("Button name='$trayTitle' toggle=On"))
    # With the icon on the pilot now owns the same native tray menu and tray-item settings as the release window
    # (#445): battery, sound mode and quick presets appear without restart, while LDAC stays hidden on Windows. The
    # rows sit below the Toggle and may need a few wheel notches at 125 %, so collect the viewport trees downward.
    $trayObservedTree = $trayOnTree
    for ($trayScroll = 0; $trayScroll -lt 6; $trayScroll++) {
        if (($trayObservedTree -match "CheckBox name='$batteryItem'") -and
            ($trayObservedTree -match "CheckBox name='$traySoundModeItem'") -and
            ($trayObservedTree -match "CheckBox name='$airplaneItem'") -and
            ($trayObservedTree -match "CheckBox name='$quickPresetItem'")) { break }
        Scroll-Window 1
        $trayObservedTree += "`n" + (Read-Tree)
    }
    $trayOnTree = $trayObservedTree
    Check 'the pilot with the icon on offers the tray-item choices its native menu uses' (
        ($trayOnTree -match "CheckBox name='$batteryItem'") -and
        ($trayOnTree -match "CheckBox name='$traySoundModeItem'") -and
        ($trayOnTree -match "CheckBox name='$airplaneItem'") -and
        ($trayOnTree -match "CheckBox name='$quickPresetItem'"))
    $null = Scroll-Tree ([regex]::Escape($airplaneItem)) 16
    Check 'the pilot tray settings publish the optional Airplane Mode choice checked by default' ((Toggle-State (Name-Pattern $airplaneItem)) -eq 'On')
    Check 'the Windows pilot with the icon on offers no LDAC tray choice' (-not ($trayOnTree -match "CheckBox name='LDAC'"))
    # Bring the Toggle back into view and focus before turning the icon off; scrolling never changed the setting.
    $null = Scroll-Tree ([regex]::Escape($trayTitle)) 16
    $null = Focus-Named (Name-Pattern $trayTitle)
    Press-Key 0x20
    Check 'the icon choice is saved off again' (Wait-Config 'tray = false')
    # the home-screen editor is wired: it is reachable from the page by name and opens its dialog. At 125 % the page
    # is one column and the aside with the editor action follows the panels below the visible part of the page, so
    # the page has to be scrolled to the aside before it can be focused or invoked.
    $settingsAsideTree = Read-Tree
    for ($settingsScroll = 0; $settingsScroll -lt 8; $settingsScroll++) {
        if ($settingsAsideTree -match [regex]::Escape("Button name='$editHome'")) { break }
        Scroll-Window 2
        $settingsAsideTree = Read-Tree
    }
    Check 'the Settings page offers the wired home-screen editor' ($settingsAsideTree -match [regex]::Escape("Button name='$editHome'"))
    Check 'the home-screen editor can be focused with the keyboard' (Focus-Named "^$editHome$")
    $null = Dump-Tree 'Settings page before the home-screen editor'
    $layoutBefore = Get-Content -LiteralPath $settingsConfig -Raw
    Press-Key 0x20
    $layoutTree = Wait-Tree ([regex]::Escape($layoutTitle))
    Save-Screenshot 'settings-layout'
    Check 'the home-screen editor opens from the Settings page' ($layoutTree -match [regex]::Escape($layoutTitle))
    Check 'the editor offers the ready-made sets' ($layoutTree -match [regex]::Escape($readySets))
    $moved = Invoke-Named "^$moveDownName$"
    Start-Sleep -Seconds 1
    $layoutAfter = Get-Content -LiteralPath $settingsConfig -Raw
    Check 'moving a card saves the new order' ($moved -and ($layoutAfter -ne $layoutBefore) -and ($layoutAfter -match 'overviewLayout = "equalizer'))
    # The editor lists only the cards the device has. After the move its rows are the equalizer, the sound mode, the
    # quick presets, the controls, Sound and effects (4), Connections (5) and Case (6); the saved order also carries
    # Comfort and Power, which this backend does not fill, so from row 4 on a row index is not a saved position.
    $null = Dump-Tree 'Home-screen editor'
    Check 'the editor lists Sound and effects, Connections and Case' (
        ($layoutTree -match [regex]::Escape("name='$layoutEffects'")) -and
        ($layoutTree -match [regex]::Escape("name='$layoutConnections'")) -and
        ($layoutTree -match [regex]::Escape("name='$layoutCase'")))
    $connectionsToggled = Toggle-Named "^$layoutConnections$"
    Start-Sleep -Seconds 1
    $connectionsTree = Dump-Tree 'Home-screen editor after hiding Connections'
    $layoutTokens = @(Saved-Layout $settingsConfig)
    Check 'the Connections row hides Connections, not Sound and effects' (
        $connectionsToggled -and ($layoutTokens -contains '!connections') -and
        ($layoutTokens -contains 'spatial') -and ($layoutTokens -notcontains '!spatial'))
    Check 'the editor shows the Connections card hidden and Sound and effects visible' (
        ($connectionsTree -match [regex]::Escape("name='$layoutConnections' toggle=Off")) -and
        ($connectionsTree -match [regex]::Escape("name='$layoutEffects' toggle=On")))
    $caseToggled = Toggle-Named "^$layoutCase$"
    Start-Sleep -Seconds 1
    $layoutTokens = @(Saved-Layout $settingsConfig)
    Check 'the Case row hides Case, not the Power card the saved order keeps hidden' (
        $caseToggled -and ($layoutTokens -contains '!case') -and ($layoutTokens -contains '!power') -and
        ($layoutTokens -contains '!connections'))
    # Row 4 moves Sound and effects past the next listed card, Connections, and the blocks the device does not have
    # keep their saved places: Comfort and the hidden Power card stay before both.
    $layoutBeforeMove = @(Saved-Layout $settingsConfig)
    $effectsBefore = [array]::IndexOf($layoutBeforeMove, 'spatial')
    $movedEffects = Invoke-Named-At "^$moveDownName$" 4
    Start-Sleep -Seconds 1
    $layoutAfterMove = @(Saved-Layout $settingsConfig)
    $effectsAfter = [array]::IndexOf($layoutAfterMove, 'spatial')
    $movedTree = Dump-Tree 'Home-screen editor after moving Sound and effects'
    $dialogTree = $movedTree.Substring($movedTree.IndexOf($layoutTitle))
    Check 'moving row 4 moves the Sound and effects card in the saved full order' (
        $movedEffects -and ($effectsBefore -eq 5) -and ($effectsAfter -eq 7))
    Check 'the Sound and effects card moves past the next listed card, Connections' (
        ($layoutAfterMove[6] -eq '!connections') -and ($layoutAfterMove[7] -eq 'spatial') -and
        ($dialogTree.IndexOf("name='$layoutConnections'") -lt $dialogTree.IndexOf("name='$layoutEffects'")))
    Check 'the moved card keeps the cards the device does not have where the saved order put them' (
        ($layoutAfterMove -join ',') -eq 'equalizer,soundMode,!quickPresets,controls,comfort,!power,!connections,spatial,!case')
    Check 'the editor closes with Done' (Invoke-Named "^$doneName$")
    $sessionEventsAfter = @(Get-Content -LiteralPath $settingsLog | Where-Object { $_ -match 'the pilot session (opened|closed)' })
    Check 'no settings change opened a second session' (($sessionEventsAfter -join ',') -eq ($sessionEventsBefore -join ','))

    # The page is scrolled to the aside: the language choice is back at the top of the page.
    Scroll-Top

    # The drop-down list rows also declare the selected row: expand the app language choice through its expand
    # pattern, read the rows' checked state, and collapse it without choosing another language. The popup shows the
    # rows around the selected language, so the check reads every row the tree publishes instead of one particular
    # neighbour: the selected language must be the only checked row and the visible rows must report their state.
    $languageTitle = if ($Language -eq 'ru') { 'Язык приложения' } else { 'App language' }
    $currentLanguage = if ($Language -eq 'ru') { 'Русский' } else { 'English' }
    $languageNames = @('English', 'مصري', 'বাংলা', 'Deutsch', 'Español', 'Français', 'עברית', 'Bahasa Indonesia', 'Italiano', '日本語', '한국어', 'Polski', 'Português (Brasil)', 'Русский', 'Türkçe', 'Українська')
    $languageCombo = Expand-Select "^$([regex]::Escape($languageTitle))$"
    $languageRows = @{}
    $deadline = (Get-Date).AddSeconds(10)
    while ((Get-Date) -lt $deadline) {
        $languageRows = @{}
        $all = $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
        foreach ($element in $all) {
            if ($element.Current.ControlType -ne [System.Windows.Automation.ControlType]::Button) { continue }
            if ($languageNames -notcontains $element.Current.Name) { continue }
            $pattern = $null
            if ($element.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$pattern)) {
                $languageRows[$element.Current.Name] = [string]$pattern.Current.ToggleState
            }
        }
        if ($languageRows.Count -ge 2 -and $languageRows.ContainsKey($currentLanguage)) { break }
        Start-Sleep -Milliseconds 250
    }
    $null = Dump-Tree 'after expanding the app language drop-down'
    $selectedLanguageRows = @($languageRows.Values | Where-Object { $_ -eq 'On' })
    $otherLanguageRows = @($languageRows.Values | Where-Object { $_ -eq 'Off' })
    Check 'the app language drop-down expands through the accessibility tree' ($null -ne $languageCombo)
    Check 'the app language drop-down rows announce the selected language' (
        ($selectedLanguageRows.Count -eq 1) -and
        ($languageRows[$currentLanguage] -eq 'On') -and
        ($otherLanguageRows.Count -ge 1))
    Check 'the app language drop-down collapses again' (Collapse-Select $languageCombo)

    # --- the app's catalog (#301): the existing Add dialog writes through the release client's path; Forget
    # releases the record's session and transport before the record leaves the catalog ---
    Check 'the sidebar My devices entry can be focused for the catalog phase' (Focus-Named "^$myDevices$")
    Press-Key 0x20
    $null = Wait-Tree "Button name='$addName'"
    $catalogDevices = Dump-Tree 'My devices page before adding a device'
    Check 'the device page offers the wired Add device action' ($catalogDevices -match [regex]::Escape($addName))
    $forgetButtonsBefore = @(Find-Pattern-Elements "^$forgetName$" ([System.Windows.Automation.InvokePattern]::Pattern))
    Check 'only saved records offer Forget before adding' ($forgetButtonsBefore.Count -eq 3)

    # The existing dialog: the exact model, then the platform's paired device the debug discovery seam answers with.
    Check 'the Add device action can be invoked' (Invoke-Named "^$addName$")
    $addDialog = Wait-Tree ([regex]::Escape($addTitle))
    Save-Screenshot 'add-device'
    Check 'the existing Add dialog opens over the same window' ($addDialog -match [regex]::Escape($addTitle))
    # The dialog's search field is the shared input: its accessible name is the hint it draws (the dialog draws no
    # separate label for it), so assistive technology can name the edit instead of reporting an unnamed field.
    $searchHint = if ($Language -eq 'ru') { 'Название или код модели, например A3954' } else { 'Model name or code, such as A3954' }
    Check 'the Add dialog search field announces its accessible name' ($null -ne (Find-Edit-Named "^$([regex]::Escape($searchHint))$"))
    Check 'the Add dialog lists the exact models' ($null -ne (Find-Element "^$spaceOnePro$"))
    Check 'the catalog has no demo mode it could not open' (-not ($addDialog -match [regex]::Escape($demoModeName)))
    Check 'the model card can be chosen' (Invoke-Named "^$spaceOnePro$")
    $addStep = Wait-Tree ([regex]::Escape($addReady))
    Check 'the dialog asks for the platform paired device' ($addStep -match [regex]::Escape($addReady))
    Check 'the dialog lists the discovered paired device' ($addStep -match [regex]::Escape($pairedTitle))
    Check 'the discovered device row can be invoked' (Invoke-Named "^$spaceOnePro$")
    $addCondition = {
        param($tree)
        ($tree -match [regex]::Escape("Text name='$connectedLabel'")) -and
        ($tree -match 'A3062') -and
        ($tree -notmatch [regex]::Escape($savedNotConnected))
    }.GetNewClosure()
    $null = Wait-Tree-Condition $addCondition 25
    $addedDevices = Dump-Tree 'My devices page after adding the Space One Pro'
    Save-Screenshot 'add-device-connected'
    Check 'adding through the existing dialog writes the record and connects it from the window' ($addedDevices -match 'A3062')
    Check 'the added record is a live card with the confirmed state' ($addedDevices -match [regex]::Escape("Text name='$connectedLabel'"))
    $forgetButtonsAdded = @(Find-Pattern-Elements "^$forgetName$" ([System.Windows.Automation.InvokePattern]::Pattern))
    Check 'the added saved record offers Forget next to the earlier records' ($forgetButtonsAdded.Count -eq 4)

    # Closing the Add dialog abandons the chosen discovery: the substituted discovery still answers every model but
    # the refused Q11i with a synthetic paired device, so a chosen discovery has a paired-device step to leave.
    $null = Wait-Tree-Condition { param($tree) $tree -match [regex]::Escape("Button name='$addName'") } 10
    $null = Invoke-Named "^$addName$"
    $null = Wait-Tree ([regex]::Escape($addTitle))
    $null = Invoke-Named "^$([regex]::Escape($cancelledModel))$"
    $cancelledStep = Wait-Tree ([regex]::Escape($addReady))
    Check 'the second dialog reaches its paired-device step for the chosen Life Q35' (($cancelledStep -match [regex]::Escape($addReady)) -and ($cancelledStep -match [regex]::Escape($cancelledModel)))
    Check 'closing the dialog cancels the chosen discovery' (Invoke-Named "^$closeName$")
    $null = Wait-Tree-Condition { param($tree) $tree -notmatch [regex]::Escape($addTitle) } 10
    Start-Sleep -Seconds 2
    $cancelledDevices = Dump-Tree 'My devices page after cancelling the Add dialog'
    # The cancelled Life Q35 was never written: the added Space One Pro card stays the only change on the page.
    Check 'a cancelled discovery adds no Life Q35 card' (-not ($cancelledDevices -match [regex]::Escape($cancelledModel)))

    # The substituted discovery refuses the Q11i: the dialog shows the model's translated catalog message (#319) and
    # writes no record.
    $null = Wait-Tree-Condition { param($tree) $tree -match [regex]::Escape("Button name='$addName'") } 10
    Check 'the Add device action opens the dialog again' (Invoke-Named "^$addName$")
    $null = Wait-Tree ([regex]::Escape($addTitle))
    Check 'another model can be chosen' (Invoke-Named '^Q11i$')
    $failedAdd = Wait-Tree ([regex]::Escape($addFailed))
    Save-Screenshot 'add-device-failed'
    Check 'the refused discovery is shown as the model catalog message' ($failedAdd -match [regex]::Escape($addFailed))
    Check 'closing the failed dialog closes it' (Invoke-Named "^$closeName$")
    $null = Wait-Tree-Condition { param($tree) $tree -notmatch [regex]::Escape($addTitle) } 10
    Start-Sleep -Seconds 2
    $afterCancel = Dump-Tree 'My devices page after closing the failed Add dialog'
    # The refused Q11i was never written: the added Space One Pro card stays the only change on the page. The check
    # names the model that was refused instead of the card that was already there.
    Check 'the refused discovery adds no Q11i card' (-not ($afterCancel -match 'Q11i'))
    Check 'the closed failed dialog kept the added Space One Pro card' ($afterCancel -match 'A3062')
    Check 'the failed Add dialog left the one session connected' ($afterCancel -match [regex]::Escape("Text name='$connectedLabel'"))

    # The existing Forget confirmation: Cancel keeps the record, confirming releases its session and removes it.
    $forgetDialogTitle = if ($Language -eq 'ru') { "Забыть ${spaceOnePro}?" } else { "Forget ${spaceOnePro}?" }
    $forgetFullDescription = if ($Language -eq 'ru') { 'Устройство пропадёт из списка вместе с его профилями и пресетами в приложении. Сопряжение в Windows сохранится.' } else { 'The device leaves this list together with its profiles and presets in the app. Its pairing with Windows stays.' }
    $forgetTitlePattern = "Text name='" + [regex]::Escape($forgetDialogTitle) + "'"
    $forgetDescriptionPattern = [regex]::Escape($forgetFullDescription)
    $devicesPagePattern = if ($Language -eq 'ru') { "Text name='Все знакомые наушники в одном месте.'" } else { "Text name='All your familiar headphones in one place.'" }
    $spaceOneProTextPattern = "Text name='" + [regex]::Escape($spaceOnePro) + "'"
    $connectedTextPattern = "Text name='" + [regex]::Escape($connectedLabel) + "'"
    $disconnectedTextPattern = "Text name='" + [regex]::Escape($disconnectedLabel) + "'"
    $devicesBottomPattern = if ($Language -eq 'ru') { "Text name='Модель и сопряжённое устройство'" } else { "Text name='A model, then its paired device'" }
    Check 'the added record can be forgotten from its card' (Invoke-Named-At "^$forgetName$" 3)
    $forgetDialogWait = Wait-Tree-Confirmed -Condition {
        param($tree)
        ($tree -match $forgetTitlePattern) -and ($tree -match $forgetDescriptionPattern)
    } -TimeoutSeconds 15
    $forgetDialog = $forgetDialogWait.Tree
    Save-Screenshot 'forget-confirm'
    Check 'the existing Forget confirmation names the record and keeps its data note' ($forgetDialogWait.Confirmed -and ($forgetDialog -match [regex]::Escape($forgetTitle)) -and ($forgetDialog -match [regex]::Escape($forgetDescription)))
    Assert-ConfirmDialogLayout -Dialog 'Forget' -Title $forgetDialogTitle -Description $forgetFullDescription -Action $forgetConfirmName -FocusScreenshot 'forget-confirm-focus'
    $forgetCancelInvoked = Invoke-Named "^$cancelName$"
    $forgetCancelled = Wait-Tree-Confirmed -Condition {
        param($tree)
        $tree -notmatch $forgetTitlePattern
    } -TimeoutSeconds 10
    $keptDevices = if ($forgetCancelled.Confirmed) { Wait-ScrolledTree ([regex]::Escape('A3062')) 20 15 } else { $forgetCancelled.Tree }
    $null = Dump-Tree 'My devices page after cancelling Forget'
    Check 'Cancel keeps the record' ($forgetCancelInvoked -and $forgetCancelled.Confirmed -and ($keptDevices -match 'A3062'))
    Check 'the cancelled Forget keeps the connected record' ($forgetCancelled.Confirmed -and ($keptDevices -match 'A3062') -and ($keptDevices -match $connectedTextPattern))
    # The dialog's own close cross runs the same cancel path: the record and its session stay, nothing is forgotten.
    $forgetOpenCross = Invoke-Named-At "^$forgetName$" 3
    $forgetDialogForCross = Wait-Tree-Confirmed -Condition {
        param($tree)
        ($tree -match $forgetTitlePattern) -and ($tree -match $forgetDescriptionPattern)
    } -TimeoutSeconds 15
    Check 'the record can be opened for its close cross' ($forgetOpenCross -and $forgetDialogForCross.Confirmed)
    $forgetCrossInvoked = Invoke-Named "^$closeName$"
    $forgetClosedState = Wait-Tree-Confirmed -Condition {
        param($tree)
        $tree -notmatch $forgetTitlePattern
    } -TimeoutSeconds 10
    Check 'the Forget confirmation can be closed with its cross' ($forgetCrossInvoked -and $forgetClosedState.Confirmed)
    $closedForget = if ($forgetClosedState.Confirmed) { Wait-ScrolledTree ([regex]::Escape('A3062')) 20 15 } else { $forgetClosedState.Tree }
    $null = Dump-Tree 'My devices page after closing Forget with its cross'
    Check 'the closed Forget keeps the connected record' ($forgetClosedState.Confirmed -and ($closedForget -match 'A3062') -and ($closedForget -match $connectedTextPattern))
    $forgetOpenConfirm = Invoke-Named-At "^$forgetName$" 3
    $forgetDialogForConfirm = Wait-Tree-Confirmed -Condition {
        param($tree)
        ($tree -match $forgetTitlePattern) -and ($tree -match $forgetDescriptionPattern)
    } -TimeoutSeconds 15
    Check 'the record can be forgotten again' ($forgetOpenConfirm -and $forgetDialogForConfirm.Confirmed)
    $forgetConfirmInvoked = Invoke-Named "^$forgetConfirmName$"
    $forgottenState = Wait-Tree-Confirmed -Condition {
        param($tree)
        ($tree -notmatch $forgetTitlePattern) -and ($tree -match $disconnectedTextPattern)
    } -TimeoutSeconds 25
    Check 'the Forget confirmation can be confirmed' ($forgetConfirmInvoked -and $forgottenState.Confirmed)
    $forgotten = $forgottenState.Tree
    $forgottenDevices = Dump-Tree 'My devices page after forgetting the active record'
    $forgottenReopened = $false
    $forgottenScan = [pscustomobject]@{ Complete = $false; Tree = ''; Steps = 0; Error = 'the confirmation did not close' }
    if ($forgottenState.Confirmed) {
        $null = Invoke-Named "^$([regex]::Escape($settingsName))$"
        $forgottenSettingsTree = Wait-ScrolledTree ([regex]::Escape($appearance)) 12 15
        $forgottenLeft = $forgottenSettingsTree -match [regex]::Escape($appearance)
        $null = Invoke-Named "^$([regex]::Escape($myDevices))$"
        $forgottenReopenedTree = Wait-ScrolledTree $devicesPagePattern 12 15
        $forgottenReopened = $forgottenLeft -and ($forgottenReopenedTree -match $devicesPagePattern)
        $forgottenScan = Read-FullPageTree -TopPattern $devicesPagePattern -BottomPattern $devicesBottomPattern
    }
    Check 'the My devices page reopens after forgetting the active record' ($forgottenState.Confirmed -and $forgottenReopened -and $forgottenScan.Complete)
    $forgottenPost = Test-DeletionPostcondition -Tree $forgottenScan.Tree -DialogPattern $forgetTitlePattern -RequiredPatterns @($devicesPagePattern) -AbsentPatterns @($spaceOneProTextPattern)
    Scroll-Top
    Save-Screenshot 'devices-forgotten'
    Check 'forgetting the active record releases its session and removes its card' ($forgottenState.Confirmed -and $forgottenReopened -and $forgottenScan.Complete -and $forgottenPost.Passed -and ($forgottenScan.Tree -match 'Space One Pro · test'))
    Check 'the window shows the connection off after the active record was forgotten' ($forgotten -match $disconnectedTextPattern)
    $forgetButtonsAfter = @(Find-Pattern-Elements "^$forgetName$" ([System.Windows.Automation.InvokePattern]::Pattern))
    Check 'the saved records that were not forgotten stay in the catalog' ($forgetButtonsAfter.Count -eq 3)

    # #345: the window no longer has a connection, so the Settings page's home-screen action is disabled. The
    # accessibility tree must publish that state instead of offering the action, and an activation request for the
    # disabled element must not fire; this is read from the tree, not from a screenshot. #341 folds the Settings page
    # into one column at the 125 % content scale this run saved, so the Home screen panel with the action follows the
    # main column below the viewport and the tree exposes it only after the page is scrolled, as the #341 phase's own
    # home-screen editor step records; scroll the page to the action before reading the state it announces.
    Check 'the Settings entry can be focused with no device connected' (Focus-Named "^$settingsName$")
    Press-Key 0x20
    $disconnectedSettings = Read-Tree
    for ($settingsScroll = 0; $settingsScroll -lt 10; $settingsScroll++) {
        if ($disconnectedSettings -match [regex]::Escape("Button name='$editHome'")) { break }
        Scroll-Window 2
        $disconnectedSettings = Read-Tree
    }
    Check 'a button disabled by the connection is announced disabled in the accessibility tree' ($disconnectedSettings -match [regex]::Escape("Button name='$editHome' disabled"))
    $disabledHome = Find-Pattern-Element "^$([regex]::Escape($editHome))$" ([System.Windows.Automation.InvokePattern]::Pattern)
    $homeFired = $false
    if ($null -ne $disabledHome) {
        try {
            $homePattern = $null
            if ($disabledHome.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern, [ref]$homePattern)) {
                $homePattern.Invoke()
                Start-Sleep -Milliseconds 700
            }
            $homeFired = (Read-Tree) -match [regex]::Escape($layoutTitle)
        } catch { $homeFired = $false }
    }
    Check 'the disabled action does not fire' (-not $homeFired)
    Save-Screenshot 'settings-disconnected'

    Check 'the window stayed open through the scenario' ([PilotApp]::IsWindowVisible($handle))
    Check 'the pilot is still the same single process' (-not $process.HasExited)

    # Closing the window ends the pilot: the event loop returns, the backend closes its one session and waits for the
    # transport release, and the process exits with success.
    [PilotApp]::PostMessage($handle, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
    $closed = $process.WaitForExit(20000)
    Check 'closing the window ends the pilot process' $closed
    Check 'the pilot exits with success after its window closes' ($closed -and $process.ExitCode -eq 0)

    # The session log is the observable proof of ownership and release; the UIA tree alone cannot show it. Every open
    # and clean close the worker performs writes one info line to <config>/logs/openscl4.log before the process leaves.
    $sessionLog = Join-Path $configDirectory 'logs/openscl4.log'
    $sessionEvents = @()
    if (Test-Path $sessionLog) {
        $sessionEvents = @(Get-Content -LiteralPath $sessionLog | ForEach-Object {
            if ($_ -match 'the pilot session opened') { 'opened' }
            elseif ($_ -match 'the pilot session closed') { 'closed' }
        })
    }
    # The scenario opens the virtual device, switches to the saved record (the previous session closes first), adds
    # and connects the Space One Pro (the saved session closes first), and forgets it (its session closes before the
    # record leaves): opened,closed,opened,closed,opened,closed. Any overlap or a missing close would change it.
    $log.Add('=== session ownership from logs/openscl4.log ===')
    $log.Add('session events: ' + ($sessionEvents -join ','))
    Check 'the session log shows one session opened at a time' (($sessionEvents -join ',') -eq 'opened,closed,opened,closed,opened,closed')
    Check 'the session log shows the last session closed before the process exited' ($closed -and $sessionEvents.Count -ge 2 -and $sessionEvents[-1] -eq 'closed')

    # --- the overview hero and the quick-toggle panel at three application content scales (#321) ---
    # The page-level runs behind the #321 acceptance criteria: each one starts on a fresh configuration seeded with
    # the language, the application's own content scale (not the system DPI) and the saved overview document, opens
    # the connected virtual Liberty 4 Pro from My devices through UI Automation, opens the Overview from the card's
    # Open button with the keyboard, measures the accessibility tree and saves a PrintWindow screenshot. The seeded
    # document is the storage format the ticket must keep: the ids in the saved order with the hidden marker, and the
    # quick-toggle choice under the release client's model spelling. The run must not rewrite it.
    $heroPanelName = if ($Language -eq 'ru') { 'Быстрые переключатели' } else { 'Quick toggles' }
    $heroAddName = if ($Language -eq 'ru') { 'Добавить переключатели' } else { 'Add quick toggles' }
    $heroLongName = if ($Language -eq 'ru') { 'Компенсация утечки звука' } else { 'Sound Leak Compensation' }
    $heroDeviceName = 'Liberty 4 Pro'
    $heroSavedLayout = 'equalizer,soundMode,!quickPresets'
    $heroSeededToggles = 'SoundcoreA3954 = ["wearingDetection", "soundLeakCompensation", "ldac"]'
    foreach ($heroScale in @('100', '110', '125')) {
        $heroConfig = Join-Path ([System.IO.Path]::GetTempPath()) ("openscl4-pilot-hero-$heroScale-" + [guid]::NewGuid().ToString('n'))
        New-Item -ItemType Directory -Force $heroConfig | Out-Null
        $heroConfigPath = Join-Path $heroConfig 'openscl4-config.toml'
        $heroConfigText = @"
language = "$Language"
contentScale = "$heroScale"
tray = false
closeToTray = false
overviewLayout = "$heroSavedLayout"

[quickToggles]
$heroSeededToggles
"@
        Set-Content -Path $heroConfigPath -Value $heroConfigText -Encoding utf8
        $heroSeeded = Get-Content -LiteralPath $heroConfigPath -Raw
        $env:OPENSCL4_CONFIG_DIR = $heroConfig
        $heroProcess = Start-Process -FilePath $ExePath -ArgumentList '--desktop-pilot' -PassThru
        $heroHandle = [IntPtr]::Zero
        for ($attempt = 0; $attempt -lt 120; $attempt++) {
            Start-Sleep -Milliseconds 250
            if ($heroProcess.HasExited) { throw "the overview hero pilot at content scale $heroScale % exited before its window opened" }
            $script:foundWindow = [IntPtr]::Zero
            $heroTarget = $heroProcess.Id
            $heroCallback = [PilotApp+EnumWindowsProc]{
                param($windowHandle, $parameter)
                $heroWindowProcessId = 0
                [PilotApp]::GetWindowThreadProcessId($windowHandle, [ref]$heroWindowProcessId) | Out-Null
                if ($heroWindowProcessId -eq $heroTarget -and [PilotApp]::IsWindowVisible($windowHandle)) {
                    $title = New-Object System.Text.StringBuilder 256
                    [PilotApp]::GetWindowTextW($windowHandle, $title, 256) | Out-Null
                    if ($title.ToString() -like '*OpenSCL4*') { $script:foundWindow = $windowHandle; return $false }
                }
                return $true
            }
            [PilotApp]::EnumWindows($heroCallback, [IntPtr]::Zero) | Out-Null
            if ($script:foundWindow -ne [IntPtr]::Zero) { $heroHandle = $script:foundWindow; break }
        }
        if ($heroHandle -eq [IntPtr]::Zero) { throw "the overview hero pilot at content scale $heroScale % opened no window" }
        Start-Sleep -Seconds 6
        $heroDpi = [PilotApp]::GetDpiForWindow($heroHandle) / 96.0
        [PilotApp]::SetWindowPos($heroHandle, [IntPtr]::Zero, 20, 10, [int][Math]::Round(1280 * $heroDpi) + 16, [int][Math]::Round(820 * $heroDpi) + 40, 0x0040) | Out-Null
        Start-Sleep -Milliseconds 800
        $window = [System.Windows.Automation.AutomationElement]::FromHandle($heroHandle)
        Ensure-Foreground
        Start-Sleep -Milliseconds 500
        # The application's content scale multiplies the theme's tokens, so the dimension bounds scale with it.
        $heroContentFactor = [double]$heroScale / 100.0
        # UIA rectangles are physical pixels; the checks state logical px, divided by the window's DPI factor.
        $heroRectOf = {
            param($element)
            $rect = $element.Current.BoundingRectangle
            [pscustomobject]@{
                Left = $rect.Left / $heroDpi
                Top = $rect.Top / $heroDpi
                Width = $rect.Width / $heroDpi
                Height = $rect.Height / $heroDpi
                Right = $rect.Right / $heroDpi
                Bottom = $rect.Bottom / $heroDpi
            }
        }

        $null = Wait-Tree-Condition {
            param($tree)
            $tree -match [regex]::Escape("Text name='$connectedLabel'")
        } 25
        $null = Wait-Tree-Condition {
            param($tree)
            $null -ne (Find-Element "^$([regex]::Escape($openName))$")
        } 15
        Check "the connected Liberty 4 Pro offers Open at content scale $heroScale %" ($null -ne (Find-Element "^$([regex]::Escape($openName))$"))
        Check "Open can be focused with the keyboard at content scale $heroScale %" (Focus-Named "^$([regex]::Escape($openName))$")
        Press-Key 0x0D
        $null = Wait-Tree-Condition {
            param($tree)
            $tree -match [regex]::Escape($editName)
        } 20
        Start-Sleep -Milliseconds 700

        $null = Dump-Tree "Overview at content scale $heroScale %"
        Save-Screenshot "overview-$heroScale" $heroHandle

        # 1. the hero is its own landmark carrying only the identity and the batteries: no button inside it
        $hero = Find-Group $heroDeviceName
        Check "the device hero at content scale $heroScale % is a landmark named after the device" ($null -ne $hero)
        if ($null -ne $hero) {
            $heroRect = & $heroRectOf $hero
            $heroButtons = @($hero.FindAll([System.Windows.Automation.TreeScope]::Descendants,
                [System.Windows.Automation.PropertyCondition]::new(
                    [System.Windows.Automation.AutomationElement]::ControlTypeProperty,
                    [System.Windows.Automation.ControlType]::Button)))
            Check "the hero at content scale $heroScale % holds no quick-toggle cell" ($heroButtons.Count -eq 0)
            $heroRow = "the hero at content scale $heroScale % is a single identity and battery row (height {0:0.0} px, at most {1:0.0} px)" -f $heroRect.Height, (170 * $heroContentFactor)
            Check $heroRow ($heroRect.Height -le 170 * $heroContentFactor)
        }

        # 2. the quick toggles are their own panel directly under the hero
        $heroPanel = Find-Group $heroPanelName
        Check "the quick toggles at content scale $heroScale % are their own panel" ($null -ne $heroPanel)
        if ($null -ne $heroPanel) {
            $heroPanelRect = & $heroRectOf $heroPanel
            if ($null -ne $hero) {
                $heroRect = & $heroRectOf $hero
                $heroGap = "the quick-toggle panel at content scale $heroScale % sits under the hero (gap {0:0.0} px)" -f ($heroPanelRect.Top - $heroRect.Bottom)
                Check $heroGap ($heroPanelRect.Top -ge $heroRect.Bottom)
                Check "the panel at content scale $heroScale % follows the hero with a compact gap" (($heroPanelRect.Top - $heroRect.Bottom) -le 24 * $heroContentFactor)
            }
            $heroStrip = "the quick-toggle panel at content scale $heroScale % is a compact strip (height {0:0.0} px, at most {1:0.0} px)" -f $heroPanelRect.Height, (100 * $heroContentFactor)
            Check $heroStrip ($heroPanelRect.Height -le 100 * $heroContentFactor)
            if ($null -ne $hero) {
                $heroRect = & $heroRectOf $hero
                Check "the quick-toggle panel at content scale $heroScale % keeps the hero width" ([Math]::Abs($heroPanelRect.Width - $heroRect.Width) -le 2)
            }

            # 3. the cells: bounded width and compact height, a long label shortened rather than widening its cell
            $heroCells = @($heroPanel.FindAll([System.Windows.Automation.TreeScope]::Descendants,
                [System.Windows.Automation.PropertyCondition]::new(
                    [System.Windows.Automation.AutomationElement]::ControlTypeProperty,
                    [System.Windows.Automation.ControlType]::Button)))
            Check "the panel at content scale $heroScale % draws the chosen toggles and the add cell" ($heroCells.Count -ge 4)
            $heroCellRects = @($heroCells | ForEach-Object { & $heroRectOf $_ })
            $heroWidestCell = 0.0
            $heroTallestCell = 0.0
            foreach ($heroCellRect in $heroCellRects) {
                if ($heroCellRect.Width -gt $heroWidestCell) { $heroWidestCell = $heroCellRect.Width }
                if ($heroCellRect.Height -gt $heroTallestCell) { $heroTallestCell = $heroCellRect.Height }
            }
            $heroCellWidth = "every quick-toggle cell at content scale $heroScale % keeps the bounded width (widest {0:0.0} px, at most {1:0.0} px)" -f $heroWidestCell, (172 * $heroContentFactor)
            Check $heroCellWidth ($heroWidestCell -le 172 * $heroContentFactor)
            $heroCellHeight = "every quick-toggle cell at content scale $heroScale % keeps the compact control height (tallest {0:0.0} px, at most {1:0.0} px)" -f $heroTallestCell, (34 * $heroContentFactor)
            Check $heroCellHeight ($heroTallestCell -le 34 * $heroContentFactor)
            Check "the cells at content scale $heroScale % stay inside the panel" (@($heroCellRects | Where-Object { $_.Top -lt $heroPanelRect.Top -or $_.Bottom -gt $heroPanelRect.Bottom }).Count -eq 0)
            $heroLongCell = @($heroCells | Where-Object { $_.Current.Name -eq $heroLongName })
            Check "the long quick-toggle name at content scale $heroScale % is a cell of its own" ($heroLongCell.Count -eq 1)
            if ($heroLongCell.Count -eq 1) {
                $heroLongRect = & $heroRectOf $heroLongCell[0]
                $heroLongText = "the long name at content scale $heroScale % is shortened inside the bounded cell (width {0:0.0} px, at most {1:0.0} px)" -f $heroLongRect.Width, (172 * $heroContentFactor)
                Check $heroLongText ($heroLongRect.Width -le 172 * $heroContentFactor)
                $heroShortCell = @($heroCells | Where-Object { $_.Current.Name -eq 'LDAC' })
                if ($heroShortCell.Count -eq 1) {
                    $heroShortRect = & $heroRectOf $heroShortCell[0]
                    Check "the long name at content scale $heroScale % does not widen the cell more than the bound" ($heroLongRect.Width -ge $heroShortRect.Width)
                }
            }
            Check "the add cell is offered at content scale $heroScale %" (@($heroCells | Where-Object { $_.Current.Name -eq $heroAddName }).Count -eq 1)
        }

        # 4. the page keeps its content inside the window horizontally
        $heroWindowRect = New-Object PilotApp+Rect
        [PilotApp]::GetWindowRect($heroHandle, [ref]$heroWindowRect) | Out-Null
        $heroWindowRight = $heroWindowRect.Right / $heroDpi
        $heroElements = $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
        $heroMaxRight = 0.0
        $heroOutside = 0
        foreach ($heroElement in $heroElements) {
            try { $heroRight = $heroElement.Current.BoundingRectangle.Right / $heroDpi } catch { continue }
            if ($heroRight -le 0) { continue }
            if ($heroRight -gt $heroMaxRight) { $heroMaxRight = $heroRight }
            if ($heroRight -gt $heroWindowRight) { $heroOutside++ }
        }
        Check "no Overview content is clipped horizontally at content scale $heroScale % (max right $([Math]::Round($heroMaxRight)) vs window right $([Math]::Round($heroWindowRight)); $heroOutside element(s) outside)" ($heroOutside -eq 0)

        # 5. the storage keeps its own format: the seeded document is unchanged by the start and the Overview
        $heroAfter = Get-Content -LiteralPath $heroConfigPath -Raw
        Check "the settings document at content scale $heroScale % keeps its layout and quick-toggle format" ($heroAfter -eq $heroSeeded)
        Check "the saved layout at content scale $heroScale % keeps the ids in order and the hidden marker" ($heroAfter -match [regex]::Escape("overviewLayout = `"$heroSavedLayout`""))
        Check "the quick-toggle choice at content scale $heroScale % is stored under the model name" ($heroAfter -match [regex]::Escape('SoundcoreA3954 = ["wearingDetection", "soundLeakCompensation", "ldac"]'))

        [PilotApp]::PostMessage($heroHandle, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
        for ($attempt = 0; $attempt -lt 40; $attempt++) {
            if ($heroProcess.HasExited) { break }
            Start-Sleep -Milliseconds 250
        }
        Check "the window at content scale $heroScale % closes and the pilot exits" ($heroProcess.HasExited)
        if (-not $heroProcess.HasExited) { $heroProcess.Kill(); $heroProcess.WaitForExit(5000) | Out-Null }
        Remove-Item -Recurse -Force $heroConfig -ErrorAction SilentlyContinue
    }

    # --- the overview grids and the home-screen editor (#322) at the three application content scales ---
    # Each run starts on a fresh configuration seeded with the language, the application's content scale and the
    # storage format the ticket must keep: the full home-screen order with the hidden marker and the quick-toggle
    # choice under the release client's model spelling. The seeded order hides the large panels, so the shortcut
    # grid and the quick-toggle grid are on screen together. The grids' column counts are computed from the measured
    # page width and the content scale, not from the window's nominal size. The editor then opens from the Overview
    # itself and moves its row 4: the moved block lands between the saved positions of the blocks the editor lists,
    # while the blocks this backend does not fill keep the places the saved order gave them.
    $gridPanelName = $heroPanelName
    $gridAddName = $heroAddName
    $gridControlsName = if ($Language -eq 'ru') { 'Управление' } else { 'Controls' }
    $gridComfortName = if ($Language -eq 'ru') { 'Комфорт' } else { 'Comfort' }
    $gridPowerName = if ($Language -eq 'ru') { 'Питание и подсказки' } else { 'Power and prompts' }
    $gridShortcutNames = @($gridControlsName, $layoutEffects, $layoutConnections, $layoutCase)
    $gridSeededLayout = '!soundMode,!equalizer,!quickPresets,controls,comfort,spatial,power,connections,case'
    $gridMovedLayout = '!soundMode,!equalizer,!quickPresets,controls,comfort,power,connections,spatial,case'
    $gridToggleOrder = @('ldac', 'wearingDetection', 'soundLeakCompensation', 'lowBatteryPrompt', 'dualConnections')
    $gridSeededToggles = 'SoundcoreA3954 = ["ldac", "wearingDetection", "soundLeakCompensation", "lowBatteryPrompt", "dualConnections"]'
    foreach ($gridScale in @('100', '110', '125')) {
        $gridConfig = Join-Path ([System.IO.Path]::GetTempPath()) ("openscl4-pilot-grids-$gridScale-" + [guid]::NewGuid().ToString('n'))
        New-Item -ItemType Directory -Force $gridConfig | Out-Null
        $gridConfigPath = Join-Path $gridConfig 'openscl4-config.toml'
        $gridConfigText = @"
language = "$Language"
contentScale = "$gridScale"
tray = false
closeToTray = false
overviewLayout = "$gridSeededLayout"

[quickToggles]
$gridSeededToggles
"@
        Set-Content -Path $gridConfigPath -Value $gridConfigText -Encoding utf8
        $gridSeeded = Get-Content -LiteralPath $gridConfigPath -Raw
        $env:OPENSCL4_CONFIG_DIR = $gridConfig
        $gridProcess = Start-Process -FilePath $ExePath -ArgumentList '--desktop-pilot' -PassThru
        $gridHandle = [IntPtr]::Zero
        for ($attempt = 0; $attempt -lt 120; $attempt++) {
            Start-Sleep -Milliseconds 250
            if ($gridProcess.HasExited) { throw "the overview grids pilot at content scale $gridScale % exited before its window opened" }
            $script:foundWindow = [IntPtr]::Zero
            $gridTarget = $gridProcess.Id
            $gridCallback = [PilotApp+EnumWindowsProc]{
                param($windowHandle, $parameter)
                $gridWindowProcessId = 0
                [PilotApp]::GetWindowThreadProcessId($windowHandle, [ref]$gridWindowProcessId) | Out-Null
                if ($gridWindowProcessId -eq $gridTarget -and [PilotApp]::IsWindowVisible($windowHandle)) {
                    $title = New-Object System.Text.StringBuilder 256
                    [PilotApp]::GetWindowTextW($windowHandle, $title, 256) | Out-Null
                    if ($title.ToString() -like '*OpenSCL4*') { $script:foundWindow = $windowHandle; return $false }
                }
                return $true
            }
            [PilotApp]::EnumWindows($gridCallback, [IntPtr]::Zero) | Out-Null
            if ($script:foundWindow -ne [IntPtr]::Zero) { $gridHandle = $script:foundWindow; break }
        }
        if ($gridHandle -eq [IntPtr]::Zero) { throw "the overview grids pilot at content scale $gridScale % opened no window" }
        Start-Sleep -Seconds 6
        $gridDpi = [PilotApp]::GetDpiForWindow($gridHandle) / 96.0
        # The grids are measured at a narrower window, where a raised content scale really drops a column.
        [PilotApp]::SetWindowPos($gridHandle, [IntPtr]::Zero, 20, 10, [int][Math]::Round(900 * $gridDpi) + 16, [int][Math]::Round(820 * $gridDpi) + 40, 0x0040) | Out-Null
        Start-Sleep -Milliseconds 800
        $window = [System.Windows.Automation.AutomationElement]::FromHandle($gridHandle)
        Ensure-Foreground
        Start-Sleep -Milliseconds 500
        $gridFactor = [double]$gridScale / 100.0
        $gridRectOf = {
            param($element)
            $rect = $element.Current.BoundingRectangle
            [pscustomobject]@{
                Left = $rect.Left / $gridDpi
                Top = $rect.Top / $gridDpi
                Width = $rect.Width / $gridDpi
                Height = $rect.Height / $gridDpi
                Right = $rect.Right / $gridDpi
                Bottom = $rect.Bottom / $gridDpi
            }
        }
        # The row counts a grid's cells are drawn in, grouped by their top edge: cells of one row share it.
        $gridRowCounts = {
            param($cells)
            $tops = @($cells | ForEach-Object { [Math]::Round($_.Top) } | Sort-Object -Unique)
            @(foreach ($top in $tops) { @($cells | Where-Object { [Math]::Round($_.Top) -eq $top }).Count })
        }
        # The number of cells in each row of a grid whose column count the width and the scale decide.
        $gridExpectedRows = {
            param([int]$count, [int]$columns)
            $rows = @()
            $remaining = $count
            while ($remaining -gt 0) {
                $cells = [Math]::Min($remaining, $columns)
                $rows += $cells
                $remaining -= $cells
            }
            @($rows)
        }

        $null = Wait-Tree-Condition {
            param($tree)
            $tree -match [regex]::Escape("Text name='$connectedLabel'")
        } 25
        $null = Wait-Tree-Condition {
            param($tree)
            $null -ne (Find-Element "^$([regex]::Escape($openName))$")
        } 15
        Check "the connected Liberty 4 Pro offers Open at content scale $gridScale %" ($null -ne (Find-Element "^$([regex]::Escape($openName))$"))
        Check "Open can be focused at content scale $gridScale %" (Focus-Named "^$([regex]::Escape($openName))$")
        Press-Key 0x0D
        $null = Wait-Tree-Condition {
            param($tree)
            $tree -match [regex]::Escape($editName)
        } 20
        Start-Sleep -Milliseconds 700
        $null = Dump-Tree "Overview grids at content scale $gridScale %"
        Save-Screenshot "grid-$gridScale" $gridHandle

        $gridWindowRect = New-Object PilotApp+Rect
        [PilotApp]::GetWindowRect($gridHandle, [ref]$gridWindowRect) | Out-Null
        $gridWindowRight = $gridWindowRect.Right / $gridDpi
        $gridHero = Find-Group $heroDeviceName
        Check "the device hero at content scale $gridScale % is a landmark named after the device" ($null -ne $gridHero)

        # 1. the shortcut grid: its cards take the column count the page's width and the content scale decide.
        $gridShortcutButtons = @($window.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition) |
            Where-Object {
                $_.Current.ControlType -eq [System.Windows.Automation.ControlType]::Button -and
                $gridShortcutNames -contains $_.Current.Name
            })
        $gridShortcutRects = @($gridShortcutButtons | ForEach-Object { & $gridRectOf $_ })
        Check "the Overview draws the four shortcut cards at content scale $gridScale %" ($gridShortcutRects.Count -eq 4)
        if ($null -ne $gridHero -and $gridShortcutRects.Count -eq 4) {
            $gridContentWidth = (& $gridRectOf $gridHero).Width
            $gridShortcutGap = 10.0 * $gridFactor
            $gridShortcutColumns = [Math]::Max(1, [Math]::Min(4, [Math]::Floor((($gridContentWidth + $gridShortcutGap) / (170.0 * $gridFactor)))))
            $gridExpectedShortcutRows = & $gridExpectedRows 4 $gridShortcutColumns
            $gridShortcutRows = & $gridRowCounts $gridShortcutRects
            Check "the shortcut grid at content scale $gridScale % takes the width-and-scale column count ($($gridShortcutRows -join ',') cards per row, expected $($gridExpectedShortcutRows -join ','))" (($gridShortcutRows -join ',') -eq ($gridExpectedShortcutRows -join ','))
            $gridNarrowShortcut = @($gridShortcutRects | Where-Object { $_.Width -lt 170.0 * $gridFactor - $gridShortcutGap - 2 } | ForEach-Object { "{0:0.#}" -f $_.Width })
            Check "every shortcut card at content scale $gridScale % keeps the scaled minimum width (narrow: $($gridNarrowShortcut -join ' '))" ($gridNarrowShortcut.Count -eq 0)
            $gridLastShortcut = @($gridShortcutRects | Sort-Object -Property Right)[-1]
            Check "the shortcut grid at content scale $gridScale % stays inside the window (right $([Math]::Round($gridLastShortcut.Right)) of $([Math]::Round($gridWindowRight)))" ($gridLastShortcut.Right -le $gridWindowRight)
            $gridOverlappingShortcuts = 0
            $gridSortedShortcuts = @($gridShortcutRects | Sort-Object -Property Left, Top)
            for ($index = 1; $index -lt $gridSortedShortcuts.Count; $index++) {
                $previous = $gridSortedShortcuts[$index - 1]
                $current = $gridSortedShortcuts[$index]
                if ([Math]::Abs($previous.Top - $current.Top) -le 2 -and $previous.Right -gt $current.Left + 1) { $gridOverlappingShortcuts++ }
            }
            Check "the shortcut cards at content scale $gridScale % do not overlap ($gridOverlappingShortcuts pair(s))" ($gridOverlappingShortcuts -eq 0)
        }

        # 2. the quick-toggle grid: the chosen toggles and the add cell share rows by the same rule.
        $gridPanel = Find-Group $gridPanelName
        Check "the quick toggles at content scale $gridScale % are their own panel" ($null -ne $gridPanel)
        if ($null -ne $gridPanel) {
            $gridPanelRect = & $gridRectOf $gridPanel
            $gridToggleButtons = @($gridPanel.FindAll([System.Windows.Automation.TreeScope]::Descendants,
                [System.Windows.Automation.PropertyCondition]::new(
                    [System.Windows.Automation.AutomationElement]::ControlTypeProperty,
                    [System.Windows.Automation.ControlType]::Button)))
            Check "the quick-toggle grid at content scale $gridScale % draws the five chosen toggles and the add cell" ($gridToggleButtons.Count -eq 6)
            Check "the add cell is offered at content scale $gridScale %" (@($gridToggleButtons | Where-Object { $_.Current.Name -eq $gridAddName }).Count -eq 1)
            if ($gridToggleButtons.Count -eq 6) {
                $gridToggleRects = @($gridToggleButtons | ForEach-Object { & $gridRectOf $_ })
                # The grid is the panel's content: the panel's own `space-3` inner padding is on both sides.
                $gridToggleGap = 8.0 * $gridFactor
                $gridToggleGridWidth = $gridPanelRect.Width - 2.0 * 12.0 * $gridFactor
                $gridToggleColumns = [Math]::Max(1, [Math]::Min(6, [Math]::Floor((($gridToggleGridWidth + $gridToggleGap) / (156.0 * $gridFactor)))))
                $gridExpectedToggleRows = & $gridExpectedRows 6 $gridToggleColumns
                $gridToggleRows = & $gridRowCounts $gridToggleRects
                Check "the quick-toggle grid at content scale $gridScale % takes the width-and-scale column count ($($gridToggleRows -join ',') cells per row, expected $($gridExpectedToggleRows -join ','))" (($gridToggleRows -join ',') -eq ($gridExpectedToggleRows -join ','))
                $gridWideToggle = @($gridToggleRects | Where-Object { $_.Width -gt 170.0 * $gridFactor + 2 } | ForEach-Object { "{0:0.#}" -f $_.Width })
                Check "every quick-toggle cell at content scale $gridScale % keeps the bounded width (wide: $($gridWideToggle -join ' '))" ($gridWideToggle.Count -eq 0)
                $gridNarrowToggle = @($gridToggleRects | Where-Object { $_.Width -lt 156.0 * $gridFactor - $gridToggleGap - 2 } | ForEach-Object { "{0:0.#}" -f $_.Width })
                Check "every quick-toggle cell at content scale $gridScale % keeps the scaled minimum width (narrow: $($gridNarrowToggle -join ' '))" ($gridNarrowToggle.Count -eq 0)
                $gridTallToggle = @($gridToggleRects | Where-Object { $_.Height -gt 31.0 * $gridFactor + 2 } | ForEach-Object { "{0:0.#}" -f $_.Height })
                Check "every quick-toggle cell at content scale $gridScale % keeps the compact height (tall: $($gridTallToggle -join ' '))" ($gridTallToggle.Count -eq 0)
                $gridLastToggle = @($gridToggleRects | Sort-Object -Property Right)[-1]
                Check "the quick-toggle grid at content scale $gridScale % stays inside its panel (right $([Math]::Round($gridLastToggle.Right)) of panel $([Math]::Round($gridPanelRect.Right)))" ($gridLastToggle.Right -le $gridPanelRect.Right + 1)
            }
            if ($null -ne $gridHero) {
                $gridHeroRect = & $gridRectOf $gridHero
                Check "the quick-toggle panel at content scale $gridScale % follows the hero" ($gridPanelRect.Top -ge $gridHeroRect.Bottom)
            }
        }

        # 3. no Overview content is clipped horizontally.
        $gridMaxRight = 0.0
        $gridOutside = 0
        $gridElements = $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
        foreach ($gridElement in $gridElements) {
            try { $gridRight = $gridElement.Current.BoundingRectangle.Right / $gridDpi } catch { continue }
            if ($gridRight -le 0) { continue }
            if ($gridRight -gt $gridMaxRight) { $gridMaxRight = $gridRight }
            if ($gridRight -gt $gridWindowRight) { $gridOutside++ }
        }
        Check "no Overview content is clipped horizontally at content scale $gridScale % (max right $([Math]::Round($gridMaxRight)) vs window right $([Math]::Round($gridWindowRight)); $gridOutside element(s) outside)" ($gridOutside -eq 0)

        # 4. the seeded storage keeps its format: the start rewrites neither the order nor the quick-toggle choice.
        $gridBefore = Get-Content -LiteralPath $gridConfigPath -Raw
        Check "the seeded settings document at content scale $gridScale % keeps its layout and quick-toggle format" ($gridBefore -eq $gridSeeded)
        Check "the saved layout at content scale $gridScale % keeps the ids in order and the hidden marker" ($gridBefore -match [regex]::Escape("overviewLayout = `"$gridSeededLayout`""))
        Check "the quick-toggle choice at content scale $gridScale % is stored under the model name" ($gridBefore -match [regex]::Escape($gridSeededToggles))

        # 5. the layout editor from the Overview: only the blocks this backend fills are listed, and a moved row
        # lands between their saved positions while the blocks it leaves out keep theirs.
        Check "the Overview offers the layout editor at content scale $gridScale %" ($null -ne (Find-Element "^$([regex]::Escape($editName))$"))
        Check "the layout editor opens from the Overview at content scale $gridScale %" (Invoke-Named "^$([regex]::Escape($editName))$")
        $gridLayoutTree = Wait-Tree ([regex]::Escape($layoutTitle)) 15
        Start-Sleep -Milliseconds 600
        $null = Dump-Tree "Home-screen editor at content scale $gridScale %"
        Save-Screenshot "layout-$gridScale" $gridHandle
        Check "the home-screen editor opens from the Overview at content scale $gridScale %" ($gridLayoutTree -match [regex]::Escape($layoutTitle))
        $gridLayoutAt = $gridLayoutTree.IndexOf($layoutTitle)
        $gridEditorTree = if ($gridLayoutAt -ge 0) { $gridLayoutTree.Substring($gridLayoutAt) } else { '' }
        Check "the editor at content scale $gridScale % lists the blocks this backend fills" (
            ($gridEditorTree -match [regex]::Escape("name='$gridControlsName'")) -and
            ($gridEditorTree -match [regex]::Escape("name='$layoutEffects'")) -and
            ($gridEditorTree -match [regex]::Escape("name='$layoutConnections'")) -and
            ($gridEditorTree -match [regex]::Escape("name='$layoutCase'")))
        Check "the editor at content scale $gridScale % leaves out the blocks this backend does not fill" (
            -not (($gridEditorTree -match [regex]::Escape("name='$gridComfortName'")) -or
                ($gridEditorTree -match [regex]::Escape("name='$gridPowerName'"))))
        $gridMoveButtons = @(Find-Pattern-Elements "^$moveDownName$" ([System.Windows.Automation.InvokePattern]::Pattern))
        Check "the editor at content scale $gridScale % lists the seven supported blocks ($($gridMoveButtons.Count) rows)" ($gridMoveButtons.Count -eq 7)
        $gridMoved = Invoke-Named-At "^$moveDownName$" 4
        Start-Sleep -Seconds 1
        $gridAfter = Get-Content -LiteralPath $gridConfigPath -Raw
        Check "moving row 4 at content scale $gridScale % saves the moved order" ($gridMoved -and ($gridAfter -match [regex]::Escape("overviewLayout = `"$gridMovedLayout`"")))
        $gridTokens = @(Saved-Layout $gridConfigPath)
        Check "the moved card at content scale $gridScale % lands between the saved positions of the listed blocks" (
            ([array]::IndexOf($gridTokens, 'connections') -eq 6) -and ([array]::IndexOf($gridTokens, 'spatial') -eq 7))
        Check "the blocks the editor leaves out keep their saved positions at content scale $gridScale %" (
            ([array]::IndexOf($gridTokens, 'comfort') -eq 4) -and ([array]::IndexOf($gridTokens, 'power') -eq 5))
        # The saved document may put the array's elements on their own lines, so the format is checked by the entry's
        # ids in the chosen order, not by the seeded file's exact whitespace.
        $gridTogglePattern = 'SoundcoreA3954\s*=\s*\[' +
            (($gridToggleOrder | ForEach-Object { '\s*"' + [regex]::Escape($_) + '"\s*,?' }) -join '') + '\s*\]'
        Check "the quick-toggle choice keeps its stored format and order at content scale $gridScale %" ($gridAfter -match $gridTogglePattern)
        Check "the editor closes with Done at content scale $gridScale %" (Invoke-Named "^$doneName$")

        [PilotApp]::PostMessage($gridHandle, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
        for ($attempt = 0; $attempt -lt 40; $attempt++) {
            if ($gridProcess.HasExited) { break }
            Start-Sleep -Milliseconds 250
        }
        Check "the window at content scale $gridScale % closes and the pilot exits" ($gridProcess.HasExited)
        if (-not $gridProcess.HasExited) { $gridProcess.Kill(); $gridProcess.WaitForExit(5000) | Out-Null }
        Remove-Item -Recurse -Force $gridConfig -ErrorAction SilentlyContinue
    }
    # --- the two-column pages and the content scale (#341) ---
    # Each run starts on a fresh configuration seeded with the requested language, the application content scale
    # (100, 110 or 125 %, not the system DPI) and the theme, connects the virtual Liberty 4 Pro and drives the wired
    # pages. At 100 and 110 % the appearance panel keeps its two columns: the aside is the right column and the Theme,
    # Content scale and Device color choices end before it. At 125 % the shell folds the page into one column: the
    # aside follows the main column below the choices and the choices use the page's width without leaving the window.
    # The 125 % runs also drive the Equalizer, Quick presets and Comfort pages: the equalizer's and the section page's
    # asides start in the left column, and the created preset card fills the one-column page. Each run screenshots the
    # Settings page; the 125 % runs also screenshot the other three pages and the settings aside below the main column.
    $scaleAppearance = if ($Language -eq 'ru') { 'Внешний вид' } else { 'Appearance' }
    $scaleAside = if ($Language -eq 'ru') { 'Ваш цвет' } else { 'Your color' }
    $scaleThemeDark = if ($Language -eq 'ru') { 'Тёмная' } else { 'Dark' }
    $scaleDeviceBlack = if ($Language -eq 'ru') { 'Чёрный' } else { 'Black' }
    $scaleProfilesTitle = if ($Language -eq 'ru') { 'Мои профили' } else { 'My profiles' }
    $scaleSectionName = if ($Language -eq 'ru') { 'Комфорт' } else { 'Comfort' }
    $scaleSectionAside = if ($Language -eq 'ru') { 'Маленькие детали' } else { 'Small details' }
    $scalePresetName = '341 preset'
    $scaleWords = New-Library-Words
    foreach ($scaleRun in @(
        @{ Scale = '100'; Theme = 'light'; Pages = $false },
        @{ Scale = '100'; Theme = 'dark'; Pages = $false },
        @{ Scale = '110'; Theme = 'light'; Pages = $false },
        @{ Scale = '110'; Theme = 'dark'; Pages = $false },
        @{ Scale = '125'; Theme = 'light'; Pages = $true },
        @{ Scale = '125'; Theme = 'dark'; Pages = $true })) {
        $scalePercent = $scaleRun.Scale
        $scaleTheme = $scaleRun.Theme
        $scalePages = $scaleRun.Pages
        $scaleTwoColumns = $scalePercent -ne '125'
        $scaleConfig = Join-Path ([System.IO.Path]::GetTempPath()) ("openscl4-pilot-scale-$scalePercent-$scaleTheme-" + [guid]::NewGuid().ToString('n'))
        New-Item -ItemType Directory -Force $scaleConfig | Out-Null
        Set-Content -Path (Join-Path $scaleConfig 'openscl4-config.toml') -Value @"
language = "$Language"
contentScale = "$scalePercent"
theme = "$scaleTheme"
tray = false
closeToTray = false
overviewLayout = "quickPresets,soundMode,equalizer,controls,comfort,spatial,power,connections,case"
"@ -Encoding utf8
        $env:OPENSCL4_CONFIG_DIR = $scaleConfig
        $scaleProcess = Start-Process -FilePath $ExePath -ArgumentList '--desktop-pilot' -PassThru
        $scaleHandle = [IntPtr]::Zero
        for ($attempt = 0; $attempt -lt 120; $attempt++) {
            Start-Sleep -Milliseconds 250
            if ($scaleProcess.HasExited) { throw "the content-scale pilot at $scalePercent % in the $scaleTheme theme exited before its window opened" }
            $script:foundWindow = [IntPtr]::Zero
            $scaleTarget = $scaleProcess.Id
            $scaleCallback = [PilotApp+EnumWindowsProc]{
                param($windowHandle, $parameter)
                $scaleWindowProcessId = 0
                [PilotApp]::GetWindowThreadProcessId($windowHandle, [ref]$scaleWindowProcessId) | Out-Null
                if ($scaleWindowProcessId -eq $scaleTarget -and [PilotApp]::IsWindowVisible($windowHandle)) {
                    $title = New-Object System.Text.StringBuilder 256
                    [PilotApp]::GetWindowTextW($windowHandle, $title, 256) | Out-Null
                    if ($title.ToString() -like '*OpenSCL4*') { $script:foundWindow = $windowHandle; return $false }
                }
                return $true
            }
            [PilotApp]::EnumWindows($scaleCallback, [IntPtr]::Zero) | Out-Null
            if ($script:foundWindow -ne [IntPtr]::Zero) { $scaleHandle = $script:foundWindow; break }
        }
        if ($scaleHandle -eq [IntPtr]::Zero) { throw "the content-scale pilot at $scalePercent % in the $scaleTheme theme opened no window" }
        $handle = $scaleHandle
        Start-Sleep -Seconds 6
        $scaleDpi = [PilotApp]::GetDpiForWindow($scaleHandle) / 96.0
        [PilotApp]::SetWindowPos($scaleHandle, [IntPtr]::Zero, 20, 10, [int][Math]::Round(1280 * $scaleDpi) + 16, [int][Math]::Round(820 * $scaleDpi) + 40, 0x0040) | Out-Null
        Start-Sleep -Milliseconds 800
        $window = [System.Windows.Automation.AutomationElement]::FromHandle($scaleHandle)
        Ensure-Foreground
        Start-Sleep -Milliseconds 500
        $scaleWindowRect = New-Object PilotApp+Rect
        [PilotApp]::GetWindowRect($scaleHandle, [ref]$scaleWindowRect) | Out-Null
        $scaleWindowLeft = $scaleWindowRect.Left / $scaleDpi
        $scaleWindowRight = $scaleWindowRect.Right / $scaleDpi
        $scaleWindowWidth = $scaleWindowRight - $scaleWindowLeft
        # UIA rectangles are physical pixels; the checks state logical px, divided by the window's DPI factor.
        $scaleRectOf = {
            param($element)
            $rect = $element.Current.BoundingRectangle
            [pscustomobject]@{
                Left = $rect.Left / $scaleDpi
                Top = $rect.Top / $scaleDpi
                Width = $rect.Width / $scaleDpi
                Height = $rect.Height / $scaleDpi
                Right = $rect.Right / $scaleDpi
                Bottom = $rect.Bottom / $scaleDpi
            }
        }
        # Scrolls the page down to an element the one-column arrangement put below the main column. The page clamps
        # the scroll at its end, so an overshoot stops at the bottom instead of hiding the element again.
        $scaleFindScrolledRect = {
            param($namePattern)
            Scroll-Window 8
            for ($scaleAttempt = 0; $scaleAttempt -lt 8; $scaleAttempt++) {
                $scaleElement = Find-Element $namePattern
                if ($null -ne $scaleElement -and -not $scaleElement.Current.IsOffscreen) { return (& $scaleRectOf $scaleElement) }
                Scroll-Window 2
            }
            return $null
        }
        $null = Wait-Tree-Condition {
            param($tree)
            $null -ne (Find-Element "^$([regex]::Escape($openName))$")
        } 25
        Check "the connected Liberty 4 Pro offers Open at $scalePercent % in the $scaleTheme theme" ($null -ne (Find-Element "^$([regex]::Escape($openName))$"))
        Check "Open can be focused at $scalePercent % in the $scaleTheme theme" (Focus-Named "^$([regex]::Escape($openName))$")
        Press-Key 0x0D
        $null = Wait-Tree-Condition {
            param($tree)
            $tree -match [regex]::Escape($editName)
        } 20
        Check "the sidebar Settings entry can be focused at $scalePercent % in the $scaleTheme theme" (Focus-Named "^$([regex]::Escape($settingsName))$")
        Press-Key 0x20
        $scaleTree = Wait-Tree ([regex]::Escape($scaleAppearance)) 20
        Start-Sleep -Milliseconds 600
        Check "the Settings page draws the appearance panel at $scalePercent % in the $scaleTheme theme" ($scaleTree -match [regex]::Escape($scaleAppearance))
        $null = Dump-Tree "Settings page at content scale $scalePercent % in the $scaleTheme theme"
        Save-Screenshot "settings-$scalePercent-$scaleTheme" $scaleHandle

        # The three segmented choices the ticket circled: the last option of each reaches furthest into the panel.
        $scaleChoices = @()
        $scaleMissingChoices = @()
        foreach ($scaleChoiceName in @($scaleThemeDark, '125%', $scaleDeviceBlack)) {
            $scaleChoice = Find-Element "^$([regex]::Escape($scaleChoiceName))$"
            if ($null -eq $scaleChoice) { $scaleMissingChoices += $scaleChoiceName; continue }
            $scaleChoices += [pscustomobject]@{ Name = $scaleChoiceName; Rect = (& $scaleRectOf $scaleChoice) }
        }
        Check "the Theme, Content scale and Device color choices are drawn at $scalePercent % in the $scaleTheme theme (missing: $($scaleMissingChoices -join ', '))" (($scaleMissingChoices.Count -eq 0) -and ($scaleChoices.Count -eq 3))
        $scaleOverflow = @($scaleChoices | Where-Object { $_.Rect.Right -gt $scaleWindowRight - 4 })
        Check "no appearance choice leaves the window at $scalePercent % in the $scaleTheme theme (right edge of $([Math]::Round($scaleWindowRight)): $(($scaleOverflow | ForEach-Object { "$($_.Name) $([Math]::Round($_.Rect.Right))" }) -join ', '))" ($scaleOverflow.Count -eq 0)
        if ($scaleTwoColumns) {
            $scaleAsideElement = Find-Element ([regex]::Escape($scaleAside))
            Check "the aside showcase is drawn at $scalePercent % in the $scaleTheme theme" ($null -ne $scaleAsideElement)
            if ($null -ne $scaleAsideElement -and $scaleChoices.Count -eq 3) {
                $scaleAsideRect = & $scaleRectOf $scaleAsideElement
                Check "the aside is the right column at $scalePercent % in the $scaleTheme theme (left $([Math]::Round($scaleAsideRect.Left)) of window $([Math]::Round($scaleWindowRight)))" ($scaleAsideRect.Left -gt $scaleWindowLeft + $scaleWindowWidth * 0.5)
                $scalePastAside = @($scaleChoices | Where-Object { $_.Rect.Right -gt $scaleAsideRect.Left - 2 })
                Check "the appearance choices end before the aside at $scalePercent % in the $scaleTheme theme (past it: $(($scalePastAside | ForEach-Object { $_.Name }) -join ', '))" ($scalePastAside.Count -eq 0)
            }
        } else {
            # One column: no aside is drawn beside the main column at the top of the page. The page scrolled down
            # publishes the aside below the main column, and its left edge tells the column it starts in.
            $scaleAsideAtTop = Find-Element ([regex]::Escape($scaleAside))
            Check "no aside is drawn beside the page at 125 % in the $scaleTheme theme" (($null -eq $scaleAsideAtTop) -or $scaleAsideAtTop.Current.IsOffscreen)
            $scaleAsideRect = & $scaleFindScrolledRect ([regex]::Escape($scaleAside))
            Check "the aside follows the main column at 125 % in the $scaleTheme theme (left $([Math]::Round($scaleAsideRect.Left)), window centre $([Math]::Round($scaleWindowLeft + $scaleWindowWidth * 0.5)))" (($null -ne $scaleAsideRect) -and ($scaleAsideRect.Left -lt $scaleWindowLeft + $scaleWindowWidth * 0.5))
            Save-Screenshot "settings-125-$scaleTheme-aside" $scaleHandle
        }

        if ($scalePages) {
            # The Equalizer keeps the aside panel with the saved profiles; in one column it follows the main column.
            Check "the sidebar opens the Equalizer page at 125 % in the $scaleTheme theme" (Invoke-Named "^$([regex]::Escape($eqName))$")
            Start-Sleep -Milliseconds 700
            Scroll-Top
            $scaleEqTree = Wait-Tree 'Equalizer bands|Полосы эквалайзера' 20
            Check "the Equalizer page is drawn at 125 % in the $scaleTheme theme" ($scaleEqTree -match 'Equalizer bands|Полосы эквалайзера')
            Save-Screenshot "equalizer-125-$scaleTheme" $scaleHandle
            $scaleEqAsideRect = & $scaleFindScrolledRect ([regex]::Escape($scaleProfilesTitle))
            Check "the saved-profile aside follows the equalizer at 125 % in the $scaleTheme theme (left $([Math]::Round($scaleEqAsideRect.Left)), window centre $([Math]::Round($scaleWindowLeft + $scaleWindowWidth * 0.5)))" (($null -ne $scaleEqAsideRect) -and ($scaleEqAsideRect.Left -lt $scaleWindowLeft + $scaleWindowWidth * 0.5))
            Save-Screenshot "equalizer-125-$scaleTheme-aside" $scaleHandle

            # A preset card fills the one-column page; the card's name takes the card's own width. The sidebar
            # carries Quick presets in SOUND since #358; the Overview's own "All presets" shortcut stays an
            # additional path to the same page, which the seeded Full home screen keeps visible.
            Check "the sidebar Overview entry opens the Overview page at 125 % in the $scaleTheme theme" (Invoke-Named "^$([regex]::Escape($overviewName))$")
            $scaleOverviewTree = Read-Tree
            for ($scaleScroll = 0; $scaleScroll -lt 10; $scaleScroll++) {
                if ($scaleOverviewTree -match [regex]::Escape($scaleWords.allPresets)) { break }
                Scroll-Window 2
                $scaleOverviewTree = Read-Tree
            }
            Check "the Overview offers the All presets shortcut at 125 % in the $scaleTheme theme" ($scaleOverviewTree -match [regex]::Escape($scaleWords.allPresets))
            Check "the All presets shortcut opens the Quick presets page at 125 % in the $scaleTheme theme" (Invoke-Named "^$([regex]::Escape($scaleWords.allPresets))$")
            $scalePresetsTree = Wait-Tree ([regex]::Escape($scaleWords.createPreset)) 20
            Scroll-Top
            Check "the Quick presets page offers the create action at 125 % in the $scaleTheme theme" ($scalePresetsTree -match [regex]::Escape($scaleWords.createPreset))
            Check "the create-preset dialog opens at 125 % in the $scaleTheme theme" (Invoke-Named "^$([regex]::Escape($scaleWords.createPreset))$")
            $null = Wait-Tree ([regex]::Escape($scaleWords.createDescription)) 20
            Check "the preset name can be written at 125 % in the $scaleTheme theme" (Set-Edit-Text $scalePresetName)
            Check "the create-preset dialog can be confirmed at 125 % in the $scaleTheme theme" (Invoke-Named "^$([regex]::Escape($scaleWords.create))$")
            Close-NewPresetEditor " at 125 % in the $scaleTheme theme"
            $scaleCreatedTree = Wait-Tree ([regex]::Escape("Button name='$($scaleWords.apply)'")) 20
            $scaleCardName = Find-Control $scalePresetName ([System.Windows.Automation.ControlType]::Text)
            Check "the created preset card is drawn at 125 % in the $scaleTheme theme" (($null -ne $scaleCardName) -and ($scaleCreatedTree -match [regex]::Escape($scalePresetName)))
            if ($null -ne $scaleCardName) {
                $scaleCardRect = & $scaleRectOf $scaleCardName
                Check "the preset card name takes the one-column page at 125 % in the $scaleTheme theme (name width $([Math]::Round($scaleCardRect.Width)) px of window $([Math]::Round($scaleWindowWidth)) px)" ($scaleCardRect.Width -gt $scaleWindowWidth * 0.5)
            }
            Save-Screenshot "presets-125-$scaleTheme" $scaleHandle

            # A device section page: the Comfort page's showcase is the same aside, below its settings in one column.
            Check "the sidebar opens the Comfort page at 125 % in the $scaleTheme theme" (Invoke-Named "^$([regex]::Escape($scaleSectionName))$")
            Start-Sleep -Milliseconds 700
            Scroll-Top
            $scaleSectionTree = Wait-Tree 'Comfortable listening|Удобно слушать' 20
            Check "the Comfort page is drawn at 125 % in the $scaleTheme theme" ($scaleSectionTree -match 'Comfortable listening|Удобно слушать')
            $scaleSectionAsideRect = & $scaleFindScrolledRect ([regex]::Escape($scaleSectionAside))
            Check "the section aside follows the settings at 125 % in the $scaleTheme theme (left $([Math]::Round($scaleSectionAsideRect.Left)), window centre $([Math]::Round($scaleWindowLeft + $scaleWindowWidth * 0.5)))" (($null -ne $scaleSectionAsideRect) -and ($scaleSectionAsideRect.Left -lt $scaleWindowLeft + $scaleWindowWidth * 0.5))
            Save-Screenshot "comfort-125-$scaleTheme" $scaleHandle
        }

        # --- the Sound mode aside (#355) ---
        # The right column of the Sound mode page draws its card from its own text: a title, an explanation and the
        # three mode tips. Every line has to be inside the window, the card has to be the right column while the page
        # keeps two and follow the main column when the page folds into one, and the window's own scroll has to reach
        # the card's last line: the page's height is its content's, not a nested viewport's. The minimum 800 x 700
        # window repeats the scroll at every content scale, because that is the smallest size the ticket names.
        $scaleSoundMode = if ($Language -eq 'ru') { 'Режим звука' } else { 'Sound mode' }
        $scaleSoundAsideTitle = if ($Language -eq 'ru') { 'Выбранная сила сохраняется.' } else { 'Your strength is remembered.' }
        $scaleSoundAsideExplanation = if ($Language -eq 'ru') { 'При возвращении к шумоподавлению' } else { 'Back in noise canceling' }
        $scaleSoundAsideNoise = if ($Language -eq 'ru') { 'Уменьшает окружающий шум.' } else { 'Lowers the noise around you.' }
        $scaleSoundAsideTransparency = if ($Language -eq 'ru') { 'Оставляет окружающие звуки слышимыми.' } else { 'Keeps the sounds around you audible.' }
        $scaleSoundAsideNormal = if ($Language -eq 'ru') { 'Без обработки окружающего звука.' } else { 'No processing of ambient sound.' }
        $scaleSoundAsideLines = @($scaleSoundAsideTitle, $scaleSoundAsideExplanation, $scaleSoundAsideNoise, $scaleSoundAsideTransparency, $scaleSoundAsideNormal)
        $scaleSoundWindowTop = $scaleWindowRect.Top / $scaleDpi
        $scaleSoundWindowBottom = $scaleWindowRect.Bottom / $scaleDpi
        Check "the sidebar opens the Sound mode page at $scalePercent % in the $scaleTheme theme" (Invoke-Named "^$([regex]::Escape($scaleSoundMode))$")
        Start-Sleep -Milliseconds 700
        Scroll-Top
        $scaleSoundTree = Scroll-Tree ([regex]::Escape($scaleSoundAsideNormal)) 20
        Check "the Sound mode aside draws its last line at $scalePercent % in the $scaleTheme theme" ($scaleSoundTree -match [regex]::Escape($scaleSoundAsideNormal))
        $scaleSoundMissing = @()
        $scaleSoundOutside = @()
        foreach ($scaleSoundLine in $scaleSoundAsideLines) {
            # Walk the page from its top for every line: in one column the card sits below the settings, and a line
            # has to be reached the way a reader reaches it.
            $null = Scroll-Tree ([regex]::Escape($scaleSoundLine)) 20
            $scaleSoundElement = Find-Element ([regex]::Escape($scaleSoundLine))
            if ($null -eq $scaleSoundElement) { $scaleSoundMissing += $scaleSoundLine; continue }
            $scaleSoundRect = & $scaleRectOf $scaleSoundElement
            if ($scaleSoundElement.Current.IsOffscreen -or ($scaleSoundRect.Top -lt $scaleSoundWindowTop - 1) -or ($scaleSoundRect.Bottom -gt $scaleSoundWindowBottom + 1) -or ($scaleSoundRect.Left -lt $scaleWindowLeft - 1) -or ($scaleSoundRect.Right -gt $scaleWindowRight + 1)) {
                $scaleSoundOutside += "$scaleSoundLine at $([Math]::Round($scaleSoundRect.Left))..$([Math]::Round($scaleSoundRect.Right)) x $([Math]::Round($scaleSoundRect.Top))..$([Math]::Round($scaleSoundRect.Bottom))"
            }
        }
        Check "the Sound mode aside draws its title, explanation and three tips at $scalePercent % in the $scaleTheme theme (missing: $($scaleSoundMissing -join ', '))" ($scaleSoundMissing.Count -eq 0)
        Check "every Sound mode aside line is inside the window at $scalePercent % in the $scaleTheme theme (outside: $($scaleSoundOutside -join '; '))" ($scaleSoundOutside.Count -eq 0)
        Scroll-Top
        if ($scaleTwoColumns) {
            $scaleSoundTitleElement = Find-Element ([regex]::Escape($scaleSoundAsideTitle))
            $scaleSoundTitleRect = if ($null -eq $scaleSoundTitleElement) { $null } else { & $scaleRectOf $scaleSoundTitleElement }
            $scaleSoundTitleLeft = if ($null -eq $scaleSoundTitleRect) { 'absent' } else { [Math]::Round($scaleSoundTitleRect.Left) }
            Check "the Sound mode aside is the right column at $scalePercent % in the $scaleTheme theme (left $scaleSoundTitleLeft of window $([Math]::Round($scaleWindowRight)))" (($null -ne $scaleSoundTitleRect) -and ($scaleSoundTitleRect.Left -gt $scaleWindowLeft + $scaleWindowWidth * 0.5))
        } else {
            $scaleSoundTitleRect = & $scaleFindScrolledRect ([regex]::Escape($scaleSoundAsideTitle))
            $scaleSoundTitleLeft = if ($null -eq $scaleSoundTitleRect) { 'absent' } else { [Math]::Round($scaleSoundTitleRect.Left) }
            Check "the Sound mode aside follows the one-column page at 125 % in the $scaleTheme theme (left $scaleSoundTitleLeft, window centre $([Math]::Round($scaleWindowLeft + $scaleWindowWidth * 0.5)))" (($null -ne $scaleSoundTitleRect) -and ($scaleSoundTitleRect.Left -lt $scaleWindowLeft + $scaleWindowWidth * 0.5))
        }
        $scaleSoundLastRect = & $scaleFindScrolledRect ([regex]::Escape($scaleSoundAsideNormal))
        $scaleSoundLastBottom = if ($null -eq $scaleSoundLastRect) { 'absent' } else { [Math]::Round($scaleSoundLastRect.Bottom) }
        Check "the Sound mode aside's last line is on screen at $scalePercent % in the $scaleTheme theme (bottom $scaleSoundLastBottom of window $([Math]::Round($scaleSoundWindowBottom)))" (($null -ne $scaleSoundLastRect) -and ($scaleSoundLastRect.Bottom -le $scaleSoundWindowBottom - 4))
        Save-Screenshot "sound-mode-$scalePercent-$scaleTheme" $scaleHandle

        # The ticket's minimum window 800 x 700: the page is one column at every content scale, and the window's own
        # scroll reaches the card's last line and every line above it.
        [PilotApp]::SetWindowPos($scaleHandle, [IntPtr]::Zero, 20, 10, [int][Math]::Round(800 * $scaleDpi) + 16, [int][Math]::Round(700 * $scaleDpi) + 40, 0x0040) | Out-Null
        Start-Sleep -Milliseconds 900
        $scaleSoundMinWindowRect = New-Object PilotApp+Rect
        [PilotApp]::GetWindowRect($scaleHandle, [ref]$scaleSoundMinWindowRect) | Out-Null
        $scaleSoundMinLeft = $scaleSoundMinWindowRect.Left / $scaleDpi
        $scaleSoundMinRight = $scaleSoundMinWindowRect.Right / $scaleDpi
        $scaleSoundMinTop = $scaleSoundMinWindowRect.Top / $scaleDpi
        $scaleSoundMinBottom = $scaleSoundMinWindowRect.Bottom / $scaleDpi
        Scroll-Top
        $scaleSoundMinLastRect = & $scaleFindScrolledRect ([regex]::Escape($scaleSoundAsideNormal))
        $scaleSoundMinLastBottom = if ($null -eq $scaleSoundMinLastRect) { 'absent' } else { [Math]::Round($scaleSoundMinLastRect.Bottom) }
        Check "the minimum window scrolls to the Sound mode aside's last line at $scalePercent % in the $scaleTheme theme (bottom $scaleSoundMinLastBottom of window $([Math]::Round($scaleSoundMinBottom)))" (($null -ne $scaleSoundMinLastRect) -and ($scaleSoundMinLastRect.Top -ge $scaleSoundMinTop - 1) -and ($scaleSoundMinLastRect.Bottom -le $scaleSoundMinBottom - 1))
        $scaleSoundMinMissing = @()
        foreach ($scaleSoundLine in $scaleSoundAsideLines) {
            $null = Scroll-Tree ([regex]::Escape($scaleSoundLine)) 24
            $scaleSoundMinElement = Find-Element ([regex]::Escape($scaleSoundLine))
            if ($null -eq $scaleSoundMinElement) { $scaleSoundMinMissing += "${scaleSoundLine}: absent"; continue }
            $scaleSoundMinRect = & $scaleRectOf $scaleSoundMinElement
            if ($scaleSoundMinElement.Current.IsOffscreen -or ($scaleSoundMinRect.Left -lt $scaleSoundMinLeft - 1) -or ($scaleSoundMinRect.Right -gt $scaleSoundMinRight + 1) -or ($scaleSoundMinRect.Top -lt $scaleSoundMinTop - 1) -or ($scaleSoundMinRect.Bottom -gt $scaleSoundMinBottom + 1)) {
                $scaleSoundMinMissing += "$scaleSoundLine at $([Math]::Round($scaleSoundMinRect.Left))..$([Math]::Round($scaleSoundMinRect.Right)) x $([Math]::Round($scaleSoundMinRect.Top))..$([Math]::Round($scaleSoundMinRect.Bottom))"
            }
        }
        Check "the minimum window reaches every Sound mode aside line at $scalePercent % in the $scaleTheme theme (unreachable: $($scaleSoundMinMissing -join '; '))" ($scaleSoundMinMissing.Count -eq 0)
        Save-Screenshot "sound-mode-800x700-$scalePercent-$scaleTheme" $scaleHandle

        [PilotApp]::PostMessage($scaleHandle, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
        for ($attempt = 0; $attempt -lt 40; $attempt++) {
            if ($scaleProcess.HasExited) { break }
            Start-Sleep -Milliseconds 250
        }
        Check "the window at $scalePercent % in the $scaleTheme theme closes and the pilot exits" ($scaleProcess.HasExited)
        if (-not $scaleProcess.HasExited) { $scaleProcess.Kill(); $scaleProcess.WaitForExit(5000) | Out-Null }
        Remove-Item -Recurse -Force $scaleConfig -ErrorAction SilentlyContinue
    }
    # --- the page heading's breadcrumb at three content scales and in both themes (#343) ---
    # The breadcrumb is a managed layout: its device name, chevron and section name must keep the same vertical
    # centre at every application content scale, and the chevron must be the layout's, not a coordinate formula.
    # Each run starts on a fresh configuration seeded with the language, the theme and the content scale, opens the
    # connected virtual Liberty 4 Pro from its card and navigates to the Controls page. The three elements are read
    # from the accessibility tree's bounding rectangles; the check allows one logical pixel between their centres.
    # The Overview has no section in its heading, so the same run proves the breadcrumb is drawn only where the
    # heading has one.
    $crumbDevice = 'Liberty 4 Pro'
    $crumbSection = if ($Language -eq 'ru') { 'Устройство' } else { 'Device' }
    $crumbTitle = if ($Language -eq 'ru') { 'Управление' } else { 'Controls' }
    $crumbMarker = if ($Language -eq 'ru') { 'Однократное нажатие' } else { 'Single press' }
    $crumbOverview = if ($Language -eq 'ru') { 'Обзор' } else { 'Overview' }
    foreach ($crumbTheme in @('light', 'dark')) {
        foreach ($crumbScale in @('100', '110', '125')) {
            $crumbCase = "content scale $crumbScale % $crumbTheme theme"
            $crumbConfig = Join-Path ([System.IO.Path]::GetTempPath()) ("openscl4-pilot-breadcrumb-$crumbTheme-$crumbScale-" + [guid]::NewGuid().ToString('n'))
            New-Item -ItemType Directory -Force $crumbConfig | Out-Null
            Set-Content -Path (Join-Path $crumbConfig 'openscl4-config.toml') -Value @"
language = "$Language"
theme = "$crumbTheme"
contentScale = "$crumbScale"
tray = false
closeToTray = false
"@ -Encoding utf8
            $env:OPENSCL4_CONFIG_DIR = $crumbConfig
            $crumbProcess = Start-Process -FilePath $ExePath -ArgumentList '--desktop-pilot' -PassThru
            $crumbHandle = [IntPtr]::Zero
            for ($attempt = 0; $attempt -lt 120; $attempt++) {
                Start-Sleep -Milliseconds 250
                if ($crumbProcess.HasExited) { throw "the breadcrumb pilot at $crumbCase exited before its window opened" }
                $script:foundWindow = [IntPtr]::Zero
                $crumbTarget = $crumbProcess.Id
                $crumbCallback = [PilotApp+EnumWindowsProc]{
                    param($windowHandle, $parameter)
                    $crumbWindowProcessId = 0
                    [PilotApp]::GetWindowThreadProcessId($windowHandle, [ref]$crumbWindowProcessId) | Out-Null
                    if ($crumbWindowProcessId -eq $crumbTarget -and [PilotApp]::IsWindowVisible($windowHandle)) {
                        $title = New-Object System.Text.StringBuilder 256
                        [PilotApp]::GetWindowTextW($windowHandle, $title, 256) | Out-Null
                        if ($title.ToString() -like '*OpenSCL4*') { $script:foundWindow = $windowHandle; return $false }
                    }
                    return $true
                }
                [PilotApp]::EnumWindows($crumbCallback, [IntPtr]::Zero) | Out-Null
                if ($script:foundWindow -ne [IntPtr]::Zero) { $crumbHandle = $script:foundWindow; break }
            }
            if ($crumbHandle -eq [IntPtr]::Zero) { throw "the breadcrumb pilot at $crumbCase opened no window" }
            Start-Sleep -Seconds 6
            $crumbDpi = [PilotApp]::GetDpiForWindow($crumbHandle) / 96.0
            # The default window is wide enough for the three breadcrumb elements at every content scale.
            [PilotApp]::SetWindowPos($crumbHandle, [IntPtr]::Zero, 20, 10, [int][Math]::Round(1280 * $crumbDpi) + 16, [int][Math]::Round(820 * $crumbDpi) + 40, 0x0040) | Out-Null
            Start-Sleep -Milliseconds 800
            $window = [System.Windows.Automation.AutomationElement]::FromHandle($crumbHandle)
            Ensure-Foreground
            Start-Sleep -Milliseconds 500
            # UIA rectangles are physical pixels; the checks state logical px, divided by the window's DPI factor.
            $crumbRectOf = {
                param($element)
                $rect = $element.Current.BoundingRectangle
                [pscustomobject]@{
                    Left = $rect.Left / $crumbDpi
                    Top = $rect.Top / $crumbDpi
                    Width = $rect.Width / $crumbDpi
                    Height = $rect.Height / $crumbDpi
                    Right = $rect.Right / $crumbDpi
                    Bottom = $rect.Bottom / $crumbDpi
                }
            }

            $null = Wait-Tree-Condition {
                param($tree)
                $tree -match [regex]::Escape("Text name='$connectedLabel'")
            } 25
            $null = Wait-Tree-Condition {
                param($tree)
                $null -ne (Find-Element "^$([regex]::Escape($openName))$")
            } 15
            Check "the connected Liberty 4 Pro offers Open at $crumbCase" ($null -ne (Find-Element "^$([regex]::Escape($openName))$"))
            Check "Open can be focused with the keyboard at $crumbCase" (Focus-Named "^$([regex]::Escape($openName))$")
            Press-Key 0x0D
            $null = Wait-Tree-Condition {
                param($tree)
                $tree -match [regex]::Escape($editName)
            } 20
            Start-Sleep -Milliseconds 700

            # The Overview's heading has no section, so it draws no breadcrumb: the section name would only come
            # from the breadcrumb, and the check is case-sensitive so the sidebar's uppercase group label cannot
            # satisfy it.
            $crumbOverviewTree = Read-Tree
            Check "the $crumbOverview heading is drawn at $crumbCase" ($crumbOverviewTree -cmatch [regex]::Escape("Text name='$crumbOverview'"))
            Check "the $crumbOverview heading draws no breadcrumb at $crumbCase" (-not ($crumbOverviewTree -cmatch [regex]::Escape("Text name='$crumbSection'")))

            Check "the sidebar offers the $crumbTitle page at $crumbCase" ($null -ne (Find-Element "^$([regex]::Escape($crumbTitle))$"))
            Check "the $crumbTitle page entry can be focused with the keyboard at $crumbCase" (Focus-Named "^$([regex]::Escape($crumbTitle))$")
            Press-Key 0x20
            $crumbTree = Wait-Tree $crumbMarker
            Check "the $crumbTitle page shows its confirmed rows at $crumbCase" ($crumbTree -match $crumbMarker)

            # The breadcrumb's device name is the link in the page content. The sidebar's device switch carries the
            # same accessible name, so the right-most of the two buttons named after the device is the link.
            $crumbName = @($window.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition) |
                Where-Object { $_.Current.ControlType -eq [System.Windows.Automation.ControlType]::Button -and $_.Current.Name -eq $crumbDevice }) |
                Sort-Object -Property { $_.Current.BoundingRectangle.Left } | Select-Object -Last 1
            Check "the $crumbTitle heading shows the device name in the breadcrumb at $crumbCase" ($null -ne $crumbName)
            $crumbSectionElement = @($window.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition) |
                Where-Object { $_.Current.ControlType -eq [System.Windows.Automation.ControlType]::Text -and $_.Current.Name -ceq $crumbSection }) |
                Where-Object { $null -ne $crumbName -and $_.Current.BoundingRectangle.Left -ge $crumbName.Current.BoundingRectangle.Right - 2 } |
                Select-Object -First 1
            Check "the $crumbTitle heading shows the section name in the breadcrumb at $crumbCase" ($null -ne $crumbSectionElement)
            # The chevron is the unnamed icon between the two: its centre line has to be inside the link's own row,
            # which is what the broken coordinate formula failed at every scale.
            $crumbChevron = $null
            if ($null -ne $crumbName -and $null -ne $crumbSectionElement) {
                $crumbNameBounds = $crumbName.Current.BoundingRectangle
                $crumbSectionBounds = $crumbSectionElement.Current.BoundingRectangle
                $crumbChevron = @($window.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition) |
                    Where-Object { $_.Current.ControlType -eq [System.Windows.Automation.ControlType]::Image -and [string]::IsNullOrEmpty($_.Current.Name) }) |
                    Where-Object {
                        $image = $_.Current.BoundingRectangle
                        $imageCentre = $image.Top + $image.Height / 2
                        $image.Left -ge $crumbNameBounds.Right - 2 -and
                        $image.Right -le $crumbSectionBounds.Left + 2 -and
                        $imageCentre -ge $crumbNameBounds.Top -and
                        $imageCentre -le $crumbNameBounds.Bottom
                    } | Select-Object -First 1
            }
            Check "the $crumbTitle heading draws the chevron between the device name and the section name at $crumbCase" ($null -ne $crumbChevron)
            if ($null -ne $crumbName -and $null -ne $crumbChevron -and $null -ne $crumbSectionElement) {
                $crumbNameRect = & $crumbRectOf $crumbName
                $crumbChevronRect = & $crumbRectOf $crumbChevron
                $crumbSectionRect = & $crumbRectOf $crumbSectionElement
                $crumbNameCentre = $crumbNameRect.Top + $crumbNameRect.Height / 2
                $crumbChevronCentre = $crumbChevronRect.Top + $crumbChevronRect.Height / 2
                $crumbSectionCentre = $crumbSectionRect.Top + $crumbSectionRect.Height / 2
                $crumbNameGap = [Math]::Abs($crumbNameCentre - $crumbChevronCentre)
                $crumbSectionGap = [Math]::Abs($crumbSectionCentre - $crumbChevronCentre)
                $crumbTextGap = [Math]::Abs($crumbNameCentre - $crumbSectionCentre)
                Check ("the device name and the chevron share a centre line at {0} (name {1:0.00}, chevron {2:0.00}, difference {3:0.00} px)" -f $crumbCase, $crumbNameCentre, $crumbChevronCentre, $crumbNameGap) ($crumbNameGap -le 1.0)
                Check ("the section name and the chevron share a centre line at {0} (section {1:0.00}, chevron {2:0.00}, difference {3:0.00} px)" -f $crumbCase, $crumbSectionCentre, $crumbChevronCentre, $crumbSectionGap) ($crumbSectionGap -le 1.0)
                Check ("the device name and the section name share a centre line at {0} (name {1:0.00}, section {2:0.00}, difference {3:0.00} px)" -f $crumbCase, $crumbNameCentre, $crumbSectionCentre, $crumbTextGap) ($crumbTextGap -le 1.0)
            }
            if ($crumbScale -eq '125') { $null = Dump-Tree "Breadcrumb at $crumbCase" }
            Save-Screenshot "breadcrumb-$crumbScale-$crumbTheme" $crumbHandle

            [PilotApp]::PostMessage($crumbHandle, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
            for ($attempt = 0; $attempt -lt 40; $attempt++) {
                if ($crumbProcess.HasExited) { break }
                Start-Sleep -Milliseconds 250
            }
            Check "the window at $crumbCase closes and the pilot exits" ($crumbProcess.HasExited)
            if (-not $crumbProcess.HasExited) { $crumbProcess.Kill(); $crumbProcess.WaitForExit(5000) | Out-Null }
            Remove-Item -Recurse -Force $crumbConfig -ErrorAction SilentlyContinue
        }
    }
    $window = $null
    $handle = [IntPtr]::Zero
    $env:OPENSCL4_CONFIG_DIR = $configDirectory

    # --- the My devices cards at the application content scales (#342) ---
    # The card keeps its fixed image and padding while its captions and action are theme dimensions, so a fixed cell
    # height drew the action outside the card's own background at 110 % and 125 %. Every run seeds the application's
    # content scale and theme (not the system DPI): the debug test opener seeds one virtual demo entry and three saved
    # records, and the run measures every card landmark and the Open/Connect action it contains through UI Automation
    # at 1280 x 820 and at the minimum 800 x 700, scrolls the Add card into the tree at the minimum width and checks
    # the card row does not meet it, and the 125 % run clicks the saved Liberty 4 Pro card's Connect action to prove
    # the scaled action still works. The element tree, like the real UI Automation tree, excludes clipped content, so
    # a card the viewport cuts keeps its measured rectangle while its action is measured where the viewport has it.
    $deviceCardNames = @('Liberty 4 Pro', 'Liberty 4 Pro · test', 'Space One Pro · test', 'P20i / P25i / R50i · test')
    function Start-Devices-Pilot([string]$Configuration) {
        $env:OPENSCL4_CONFIG_DIR = $Configuration
        $devicesProcess = Start-Process -FilePath $ExePath -ArgumentList '--desktop-pilot' -PassThru
        $devicesHandle = [IntPtr]::Zero
        for ($attempt = 0; $attempt -lt 120; $attempt++) {
            Start-Sleep -Milliseconds 250
            if ($devicesProcess.HasExited) { throw "the devices scale pilot in $Configuration exited before its window opened" }
            $script:foundWindow = [IntPtr]::Zero
            $devicesTarget = $devicesProcess.Id
            $devicesCallback = [PilotApp+EnumWindowsProc]{
                param($window, $parameter)
                $devicesWindowProcessId = 0
                [PilotApp]::GetWindowThreadProcessId($window, [ref]$devicesWindowProcessId) | Out-Null
                if ($devicesWindowProcessId -eq $devicesTarget -and [PilotApp]::IsWindowVisible($window)) {
                    $title = New-Object System.Text.StringBuilder 256
                    [PilotApp]::GetWindowTextW($window, $title, 256) | Out-Null
                    if ($title.ToString() -like '*OpenSCL4*') { $script:foundWindow = $window; return $false }
                }
                return $true
            }
            [PilotApp]::EnumWindows($devicesCallback, [IntPtr]::Zero) | Out-Null
            if ($script:foundWindow -ne [IntPtr]::Zero) { $devicesHandle = $script:foundWindow; break }
        }
        if ($devicesHandle -eq [IntPtr]::Zero) { throw 'the devices scale pilot opened no window' }
        Start-Sleep -Seconds 8
        return [pscustomobject]@{ Process = $devicesProcess; Handle = $devicesHandle }
    }
    # The card landmarks: every card is a region named after its device. The names are product names from the seeded
    # records, so they read the same in both languages.
    function Find-Devices-Cards([System.Windows.Automation.AutomationElement]$Root) {
        $cards = New-Object System.Collections.Generic.List[object]
        $all = $Root.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
        foreach ($element in $all) {
            if ($element.Current.ControlType -ne [System.Windows.Automation.ControlType]::Group) { continue }
            if ($deviceCardNames -notcontains $element.Current.Name) { continue }
            $cards.Add($element)
        }
        return $cards.ToArray()
    }
    # The card's action, found inside its own landmark rather than by position: the live card offers Open, the saved
    # records Connect.
    function Find-Devices-Card-Action($Card) {
        $buttons = @($Card.FindAll([System.Windows.Automation.TreeScope]::Descendants,
            [System.Windows.Automation.PropertyCondition]::new(
                [System.Windows.Automation.AutomationElement]::ControlTypeProperty,
                [System.Windows.Automation.ControlType]::Button)))
        foreach ($button in $buttons) {
            if ($button.Current.Name -eq $openName) { return [pscustomobject]@{ Element = $button; Name = $openName; State = 'connected' } }
            if ($button.Current.Name -eq $connectName) { return [pscustomobject]@{ Element = $button; Name = $connectName; State = 'saved' } }
        }
        return $null
    }
    # The Add card's cell: the page heading offers an Add device action too, and the cell is the taller of the two.
    function Find-Devices-Add-Cell([System.Windows.Automation.AutomationElement]$Root, [double]$Dpi, [double]$Factor) {
        $all = $Root.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
        foreach ($element in $all) {
            if ($element.Current.ControlType -ne [System.Windows.Automation.ControlType]::Button) { continue }
            if ($element.Current.Name -ne $addName) { continue }
            $rect = $element.Current.BoundingRectangle
            if ($rect.Height / $Dpi -gt 100 * $Factor) { return $element }
        }
        return $null
    }
    # One card and its action as logical rectangles: UI Automation reports physical pixels, so every coordinate is
    # divided by the window's DPI factor and the checks state the window's own logical pixels. A card whose action is
    # outside the viewport keeps the card rectangle and has no action measurement.
    function Measure-Devices-Cards([System.Windows.Automation.AutomationElement]$Root, [double]$Dpi) {
        $measured = New-Object System.Collections.Generic.List[object]
        foreach ($cardElement in (Find-Devices-Cards $Root)) {
            $cardRect = $cardElement.Current.BoundingRectangle
            $card = [pscustomobject]@{
                Left = $cardRect.Left / $Dpi; Top = $cardRect.Top / $Dpi
                Right = $cardRect.Right / $Dpi; Bottom = $cardRect.Bottom / $Dpi
                Width = $cardRect.Width / $Dpi; Height = $cardRect.Height / $Dpi
            }
            $actionElement = $null
            $actionName = ''
            $state = 'no-action'
            $action = $null
            $actionMeasure = Find-Devices-Card-Action $cardElement
            if ($null -ne $actionMeasure) {
                $actionElement = $actionMeasure.Element
                $actionName = $actionMeasure.Name
                $state = $actionMeasure.State
                $actionRect = $actionMeasure.Element.Current.BoundingRectangle
                $action = [pscustomobject]@{
                    Left = $actionRect.Left / $Dpi; Top = $actionRect.Top / $Dpi
                    Right = $actionRect.Right / $Dpi; Bottom = $actionRect.Bottom / $Dpi
                    Width = $actionRect.Width / $Dpi; Height = $actionRect.Height / $Dpi
                }
            }
            $measured.Add([pscustomobject]@{
                Name = $cardElement.Current.Name
                Element = $cardElement
                ActionElement = $actionElement
                ActionName = $actionName
                State = $state
                Card = $card
                Action = $action
            })
        }
        return $measured.ToArray()
    }
    $devicesRuns = @(
        [pscustomobject]@{ Scale = '100'; Theme = 'light'; Sizes = @('1280', '800'); Click = $false },
        [pscustomobject]@{ Scale = '110'; Theme = 'light'; Sizes = @('1280', '800'); Click = $false },
        [pscustomobject]@{ Scale = '125'; Theme = 'light'; Sizes = @('1280', '800'); Click = $true },
        [pscustomobject]@{ Scale = '125'; Theme = 'dark'; Sizes = @('1280', '800'); Click = $false })
    foreach ($run in $devicesRuns) {
        $devicesConfig = Join-Path ([System.IO.Path]::GetTempPath()) ("openscl4-pilot-devices-$($run.Scale)-$($run.Theme)-" + [guid]::NewGuid().ToString('n'))
        New-Item -ItemType Directory -Force $devicesConfig | Out-Null
        Set-Content -Path (Join-Path $devicesConfig 'openscl4-config.toml') -Value @"
language = "$Language"
theme = "$($run.Theme)"
contentScale = "$($run.Scale)"
tray = false
closeToTray = false
"@ -Encoding utf8
        $devicesPilot = Start-Devices-Pilot $devicesConfig
        $devicesProcess = $devicesPilot.Process
        $devicesHandle = $devicesPilot.Handle
        $deviceDpi = [PilotApp]::GetDpiForWindow($devicesHandle) / 96.0
        $deviceFactor = [double]$run.Scale / 100.0
        $window = [System.Windows.Automation.AutomationElement]::FromHandle($devicesHandle)
        $handle = $devicesHandle
        Ensure-Foreground
        $null = Wait-Tree-Condition {
            param($tree)
            $tree -match [regex]::Escape("Text name='$connectedLabel'")
        } 25
        foreach ($sizeName in $run.Sizes) {
            $logicalWidth = if ($sizeName -eq '800') { 800 } else { 1280 }
            $logicalHeight = if ($sizeName -eq '800') { 700 } else { 820 }
            [PilotApp]::SetWindowPos($devicesHandle, [IntPtr]::Zero, 20, 10, [int][Math]::Round($logicalWidth * $deviceDpi) + 16, [int][Math]::Round($logicalHeight * $deviceDpi) + 40, 0x0040) | Out-Null
            Start-Sleep -Milliseconds 1000
            $window = [System.Windows.Automation.AutomationElement]::FromHandle($devicesHandle)
            $handle = $devicesHandle
            Ensure-Foreground
            $null = Wait-Tree-Condition {
                param($tree)
                $tree -match [regex]::Escape('SOUNDCORE · A3954')
            } 20
            $measured = @(Measure-Devices-Cards $window $deviceDpi)
            $windowSize = if ($sizeName -eq '800') { '800 x 700' } else { '1280 x 820' }
            $where = "at content scale $($run.Scale) % in a $windowSize window"
            $null = Dump-Tree "My devices $where"
            $shotName = if ($run.Theme -eq 'dark') { "devices-dark-$($run.Scale)-$sizeName" } else { "devices-$($run.Scale)-$sizeName" }
            Save-Screenshot $shotName $devicesHandle
            $minimumHeight = 360 * $deviceFactor
            $actionsSeen = 0
            foreach ($card in $measured) {
                Check ("the {0} card {1} keeps the scaled cell height (height {2:0.0} px, expected at least {3:0.0} px)" -f $card.Name, $where, $card.Card.Height, $minimumHeight) ($card.Card.Height -ge $minimumHeight - 2)
                if ($null -eq $card.Action) { continue }
                $actionsSeen++
                $inside = ($card.Action.Left -ge $card.Card.Left - 2) -and
                    ($card.Action.Right -le $card.Card.Right + 2) -and
                    ($card.Action.Top -ge $card.Card.Top - 2) -and
                    ($card.Action.Bottom -le $card.Card.Bottom + 2)
                Check ("the {0} card's {1} action {2} stays inside the card background (action {3:0.0} x {4:0.0} at card {5:0.0} x {6:0.0}, card {7:0.0}..{8:0.0})" -f $card.Name, $card.ActionName, $where, $card.Action.Width, $card.Action.Height, $card.Card.Width, $card.Card.Height, $card.Card.Top, $card.Card.Bottom) $inside
            }
            if ($sizeName -eq '1280') {
                Check "the My devices page $where shows every seeded device card" (@($measured).Count -eq $deviceCardNames.Count)
                Check "the My devices page $where shows the connected Open action and the saved Connect actions" (
                    (@($measured | Where-Object { $_.State -eq 'connected' }).Count -eq 1) -and
                    (@($measured | Where-Object { $_.State -eq 'saved' }).Count -ge 2))
            } else {
                Check "the My devices page $where shows its first card row" (@($measured).Count -ge 2)
                Check "the My devices page $where keeps a card action inside the viewport" ($actionsSeen -ge 1)
            }
            if ($sizeName -eq '800') {
                # At the minimum width the five grid cells take three rows: scroll until the Add card is in the
                # accessibility tree, which excludes the content the viewport cuts, and check that the last card row
                # does not meet it.
                Scroll-Top
                $addCell = $null
                for ($notch = 0; $notch -lt 16 -and $null -eq $addCell; $notch++) {
                    Scroll-Window 1
                    Start-Sleep -Milliseconds 300
                    $window = [System.Windows.Automation.AutomationElement]::FromHandle($devicesHandle)
                    $addCell = Find-Devices-Add-Cell $window $deviceDpi $deviceFactor
                }
                Check "the Add card $where is offered below the card rows" ($null -ne $addCell)
                if ($null -ne $addCell) {
                    $addRect = $addCell.Current.BoundingRectangle
                    $addTop = $addRect.Top / $deviceDpi
                    $addHeight = $addRect.Height / $deviceDpi
                    Check ("the Add card {0} keeps the scaled cell height (height {1:0.0} px, expected at least {2:0.0} px)" -f $where, $addHeight, $minimumHeight) ($addHeight -ge $minimumHeight - 2)
                    $scrolledCards = @(Find-Devices-Cards $window)
                    Check "the card row above the Add card $where stays in the tree" ($scrolledCards.Count -ge 1)
                    $rowBottom = 0.0
                    foreach ($scrolledCard in $scrolledCards) {
                        $scrolledAction = Find-Devices-Card-Action $scrolledCard
                        $scrolledRect = $scrolledCard.Current.BoundingRectangle
                        $cardBottom = $scrolledRect.Bottom / $deviceDpi
                        if ($cardBottom -gt $rowBottom) { $rowBottom = $cardBottom }
                        $state = if ($null -ne $scrolledAction) { $scrolledAction.State } else { 'card' }
                        Check ("the {0} card {1} does not reach the Add card below it (card bottom {2:0.0} px, Add card top {3:0.0} px)" -f $state, $where, $cardBottom, $addTop) ($addTop -ge $cardBottom - 2)
                    }
                    Check ("the Add card {0} starts one grid gap below the last card row (gap {1:0.0} px, expected 18 px)" -f $where, ($addTop - $rowBottom)) ([Math]::Abs($addTop - $rowBottom - 18) -le 2)
                }
            }
            if ($run.Click -and $sizeName -eq '1280') {
                # The scaled action must still be a working button: invoking the saved Liberty 4 Pro card's Connect
                # opens that record through the session, and its card then offering Open is the confirmed state.
                $target = @($measured | Where-Object { $_.Name -eq 'Liberty 4 Pro · test' })
                $invoked = $false
                if ($target.Count -eq 1 -and $null -ne $target[0].ActionElement -and $target[0].ActionName -eq $connectName) {
                    $invokePattern = $null
                    if ($target[0].ActionElement.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern, [ref]$invokePattern)) {
                        $invokePattern.Invoke()
                        Start-Sleep -Milliseconds 800
                        $invoked = $true
                    }
                }
                $clickConfirmed = $false
                $deadline = (Get-Date).AddSeconds(25)
                while ((Get-Date) -lt $deadline -and -not $clickConfirmed) {
                    $cardsNow = @(Find-Devices-Cards ([System.Windows.Automation.AutomationElement]::FromHandle($devicesHandle)))
                    foreach ($cardNow in $cardsNow) {
                        if ($cardNow.Current.Name -ne 'Liberty 4 Pro · test') { continue }
                        $actionNow = Find-Devices-Card-Action $cardNow
                        if ($null -ne $actionNow -and $actionNow.Name -eq $openName) { $clickConfirmed = $true }
                    }
                    if (-not $clickConfirmed) { Start-Sleep -Milliseconds 300 }
                }
                $clickedTree = Dump-Tree "My devices after clicking Connect at content scale $($run.Scale) %"
                Check "the saved card's Connect action clicks at content scale $($run.Scale) %" $invoked
                Check "the clicked Connect action opens the saved record at content scale $($run.Scale) %" $clickConfirmed
                Check "the clicked card shows the confirmed connection at content scale $($run.Scale) %" ($clickedTree -match [regex]::Escape("Text name='$connectedLabel'"))
                Check "the unused demo card shows its demo state at content scale $($run.Scale) %" ($clickedTree -match [regex]::Escape($demoNotConnected))
                Save-Screenshot "devices-connected-$($run.Scale)" $devicesHandle
            }
        }
        [PilotApp]::PostMessage($devicesHandle, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
        $devicesClosed = $devicesProcess.WaitForExit(20000)
        Check "the devices run at content scale $($run.Scale) % closes the pilot with success" ($devicesClosed -and $devicesProcess.ExitCode -eq 0)
        if (-not $devicesProcess.HasExited) { $devicesProcess.Kill(); $devicesProcess.WaitForExit(5000) | Out-Null }
        Remove-Item -Recurse -Force $devicesConfig -ErrorAction SilentlyContinue
    }
    $window = $null
    $env:OPENSCL4_CONFIG_DIR = $configDirectory

    # --- a start on a saved 1.x configuration: the window opens in it and the start does not rewrite the file ---
    $savedConfigDirectory = Join-Path ([System.IO.Path]::GetTempPath()) ("openscl4-pilot-saved-" + [guid]::NewGuid().ToString('n'))
    New-Item -ItemType Directory -Force $savedConfigDirectory | Out-Null
    $savedConfigPath = Join-Path $savedConfigDirectory 'openscl4-config.toml'
    $savedConfigText = @"
theme = "dark"
accent = "rose"
contentScale = "125"
overviewLayout = "equalizer,soundMode,!quickPresets"
language = "$Language"
tray = false
closeToTray = false
"@
    Set-Content -Path $savedConfigPath -Value $savedConfigText -Encoding utf8
    $env:OPENSCL4_CONFIG_DIR = $savedConfigDirectory
    $savedProcess = Start-Process -FilePath $ExePath -ArgumentList '--desktop-pilot' -PassThru
    $savedHandle = [IntPtr]::Zero
    for ($attempt = 0; $attempt -lt 120; $attempt++) {
        Start-Sleep -Milliseconds 250
        if ($savedProcess.HasExited) { throw 'the pilot on a saved configuration exited before its window opened' }
        $script:foundWindow = [IntPtr]::Zero
        $savedTarget = $savedProcess.Id
        $savedCallback = [PilotApp+EnumWindowsProc]{
            param($window, $parameter)
            $savedWindowProcessId = 0
            [PilotApp]::GetWindowThreadProcessId($window, [ref]$savedWindowProcessId) | Out-Null
            if ($savedWindowProcessId -eq $savedTarget -and [PilotApp]::IsWindowVisible($window)) {
                $title = New-Object System.Text.StringBuilder 256
                [PilotApp]::GetWindowTextW($window, $title, 256) | Out-Null
                if ($title.ToString() -like '*OpenSCL4*') { $script:foundWindow = $window; return $false }
            }
            return $true
        }
        [PilotApp]::EnumWindows($savedCallback, [IntPtr]::Zero) | Out-Null
        if ($script:foundWindow -ne [IntPtr]::Zero) { $savedHandle = $script:foundWindow; break }
    }
    Check 'a start on a saved 1.x configuration opens its window' ($savedHandle -ne [IntPtr]::Zero)
    Start-Sleep -Seconds 8
    if ($savedHandle -ne [IntPtr]::Zero) {
        $window = [System.Windows.Automation.AutomationElement]::FromHandle($savedHandle)
        $savedDevices = Dump-Tree 'My devices page of the saved 1.x configuration'
        $myDevicesSaved = if ($Language -eq 'ru') { 'Мои устройства' } else { 'My devices' }
        Check 'the saved language reaches the window at start' ($savedDevices -match [regex]::Escape($myDevicesSaved))
        $overviewSaved = if ($Language -eq 'ru') { 'Обзор' } else { 'Overview' }
        Check 'the saved configuration opens the Overview entry' (Focus-Named "^$overviewSaved$")
        Press-Key 0x20
        $savedOverview = Wait-Tree 'Your sound|Ваше звучание'
        $equalizerBlock = if ($Language -eq 'ru') { 'Ваше звучание' } else { 'Your sound' }
        # The Overview block keeps the release window's own title (`BlockText.title(BlockKind.sound-mode)`), which is
        # "Sound mode"/"Режим звука". The sidebar also names the Sound mode page, so the block is searched after the
        # equalizer block: the sidebar entry comes before the page content in the automation tree.
        $soundModeBlock = if ($Language -eq 'ru') { 'Режим звука' } else { 'Sound mode' }
        $equalizerAt = $savedOverview.IndexOf($equalizerBlock)
        $soundModeAt = if ($equalizerAt -ge 0) { $savedOverview.IndexOf($soundModeBlock, $equalizerAt) } else { -1 }
        Check 'the saved Overview carries the equalizer and sound mode blocks' (($equalizerAt -ge 0) -and ($soundModeAt -ge 0))
        Check 'the saved card order puts the equalizer before the sound mode' ($soundModeAt -gt $equalizerAt)
        Save-Screenshot 'saved-config-overview' $savedHandle
        Check 'the start on a saved configuration does not rewrite the file' ((Get-Content -LiteralPath $savedConfigPath -Raw).Trim() -eq $savedConfigText.Trim())
    }
    $savedProcess.Kill()
    $savedProcess.WaitForExit(5000) | Out-Null
    Remove-Item -Recurse -Force $savedConfigDirectory -ErrorAction SilentlyContinue
    $env:OPENSCL4_CONFIG_DIR = $configDirectory

    # --- the model-sized sound and equalizer pages: a saved Space One Pro and P20i record ---
    # The debug-only seam adds one saved record per model; each record opens through the virtual responder of its own
    # model, so this phase drives the ambient-mode tiles and the factory preset chips without Bluetooth or hardware.
    $modelsConfig = Join-Path ([System.IO.Path]::GetTempPath()) ("openscl4-pilot-models-" + [guid]::NewGuid().ToString('n'))
    New-Item -ItemType Directory -Force $modelsConfig | Out-Null
    # This phase closes the window, so it keeps the app out of the notification area exactly like the main scenario.
    Set-Content -Path (Join-Path $modelsConfig 'openscl4-config.toml') -Value @"
language = "$Language"
tray = false
closeToTray = false
"@ -Encoding utf8
    $env:OPENSCL4_CONFIG_DIR = $modelsConfig
    $modelsProcess = Start-Process -FilePath $ExePath -ArgumentList '--desktop-pilot' -PassThru
    $modelsHandle = [IntPtr]::Zero
    for ($attempt = 0; $attempt -lt 120; $attempt++) {
        Start-Sleep -Milliseconds 250
        if ($modelsProcess.HasExited) { throw 'the model pages pilot exited before its window opened' }
        $script:foundWindow = [IntPtr]::Zero
        $modelsTarget = $modelsProcess.Id
        $modelsCallback = [PilotApp+EnumWindowsProc]{
            param($window, $parameter)
            $windowProcessId = 0
            [PilotApp]::GetWindowThreadProcessId($window, [ref]$windowProcessId) | Out-Null
            if ($windowProcessId -eq $modelsTarget -and [PilotApp]::IsWindowVisible($window)) {
                $title = New-Object System.Text.StringBuilder 256
                [PilotApp]::GetWindowTextW($window, $title, 256) | Out-Null
                if ($title.ToString() -like '*OpenSCL4*') { $script:foundWindow = $window; return $false }
            }
            return $true
        }
        [PilotApp]::EnumWindows($modelsCallback, [IntPtr]::Zero) | Out-Null
        if ($script:foundWindow -ne [IntPtr]::Zero) { $modelsHandle = $script:foundWindow; break }
    }
    Check 'the model pages phase opened its window' ($modelsHandle -ne [IntPtr]::Zero)
    Start-Sleep -Seconds 8
    if ($modelsHandle -ne [IntPtr]::Zero) {
        $window = [System.Windows.Automation.AutomationElement]::FromHandle($modelsHandle)
        $handle = $modelsHandle
        $retryName = if ($Language -eq 'ru') { 'Повторить' } else { 'Retry' }
        $modelsDevices = Dump-Tree 'My devices page of the model records'
        Check 'the catalog offers the saved Space One Pro record' ($modelsDevices -match 'SOUNDCORE · A3062')
        Check 'the catalog offers the saved P20i record' ($modelsDevices -match 'SOUNDCORE · A3949')
        # The card is chosen by the model code it names, never by its position: the saved cards follow the user's
        # catalog order (#301) and another branch changes it. A card offers the Open action only once the session
        # confirmed that record's own model, so the action is the confirmation the scenario reads.
        Check 'the saved Space One Pro record connects through its own model' (Invoke-Card-Action 'A3062' $connectName)
        Check 'the saved Space One Pro record is the confirmed open card' (Wait-Card-Action 'A3062' $openName)
        $soundModeName = if ($Language -eq 'ru') { 'Режим звука' } else { 'Sound mode' }
        Check 'the sidebar offers the Sound mode page for the confirmed ambient model' ($null -ne (Find-Element "^$soundModeName$"))
        # The sidebar entries and the mode chips are activated through UI Automation patterns, so the scenario does not
        # depend on which window of the desktop currently holds the keyboard focus.
        Check 'the Sound mode entry opens from the sidebar' (Invoke-Named "^$soundModeName$")
        # The tiles carry the library's own words for the modes, which are the window's words for every sound mode.
        $tileNoiseLabel = if ($Language -eq 'ru') { 'Шумоподавление' } else { 'Noise Canceling' }
        $tileTransparencyLabel = if ($Language -eq 'ru') { 'Прозрачность' } else { 'Transparency' }
        $tileNormalLabel = if ($Language -eq 'ru') { 'Обычный' } else { 'Normal' }
        $models = Wait-Tree "Button name='$tileNoiseLabel'"
        Save-Screenshot 'sound-modes-tiles' $modelsHandle
        Check 'the Sound mode page draws the ambient modes as tiles' (
            ($models -match [regex]::Escape("Button name='$tileNoiseLabel'")) -and
            ($models -match [regex]::Escape("Button name='$tileTransparencyLabel'")) -and
            ($models -match [regex]::Escape("Button name='$tileNormalLabel'")))
        $checkedTile = {
            param([string]$label)
            $found = $false
            $elements = @(Find-Pattern-Elements "^$([regex]::Escape($label))$" ([System.Windows.Automation.TogglePattern]::Pattern))
            foreach ($element in $elements) {
                if ($element.Current.ControlType -ne [System.Windows.Automation.ControlType]::Button) { continue }
                $pattern = $null
                if ($element.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$pattern)) {
                    $found = $pattern.Current.ToggleState -eq [System.Windows.Automation.ToggleState]::On
                }
                if ($found) { break }
            }
            $found
        }
        Check 'the confirmed Normal mode is the checked tile' (& $checkedTile $tileNormalLabel)
        # The tile's accessibility toggle runs the same action a click does; the checked tile moves only when the
        # session's fresh snapshot reports the requested mode.
        $noiseTiles = @(Find-Pattern-Elements "^$([regex]::Escape($tileNoiseLabel))$" ([System.Windows.Automation.TogglePattern]::Pattern))
        $noiseTile = $null
        foreach ($element in $noiseTiles) {
            if ($element.Current.ControlType -eq [System.Windows.Automation.ControlType]::Button) { $noiseTile = $element; break }
        }
        if ($null -ne $noiseTile) {
            $pattern = $null
            $noiseTile.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$pattern) | Out-Null
            $pattern.Toggle()
        }
        $noiseSelected = $false
        $deadline = (Get-Date).AddSeconds(20)
        while ((Get-Date) -lt $deadline -and -not $noiseSelected) {
            $noiseSelected = & $checkedTile $tileNoiseLabel
            if (-not $noiseSelected) { Start-Sleep -Milliseconds 300 }
        }
        $afterMode = Dump-Tree 'Sound mode page after choosing noise canceling'
        Save-Screenshot 'sound-modes-changed' $modelsHandle
        Check 'the confirmed ambient mode selects its tile' $noiseSelected
        Check 'the confirmed mode change needed no error banner' ($afterMode -notmatch [regex]::Escape("Button name='$retryName'"))

        # The P20i record: its equalizer page lists the factory presets and shows the curve read-only.
        $myDevicesName = if ($Language -eq 'ru') { 'Мои устройства' } else { 'My devices' }
        Check 'the sidebar My devices entry opens for the next model record' (Invoke-Named "^$myDevicesName$")
        $null = Wait-Tree "Button name='$connectName$"
        # The cards are in two grid rows because the cell height follows the content scale (#342); the second row's
        # action is below the default window's viewport, and the accessibility tree excludes clipped content, so
        # scroll the page until the P20i card's action is in the tree before invoking it.
        for ($notch = 0; $notch -lt 4 -and $null -eq (Find-Card-Action 'A3949' $connectName); $notch++) { Scroll-Window 1 }
        # With the Space One Pro live, the P20i record is again found by its code rather than by the remaining
        # positions: the connected card changes which actions the other cards offer.
        Check 'the saved P20i record connects through its own model' (Invoke-Card-Action 'A3949' $connectName)
        for ($notch = 0; $notch -lt 4 -and $null -eq (Find-Card-Action 'A3949' $openName); $notch++) { Scroll-Window 1 }
        Check 'the saved P20i record is the confirmed open card' (Wait-Card-Action 'A3949' $openName)
        Check 'the P20i equalizer entry opens from the sidebar' (Invoke-Named "^$eqName$")
        $allProfiles = if ($Language -eq 'ru') { 'Все профили (22)' } else { 'All profiles (22)' }
        $builtinOnly = if ($Language -eq 'ru') { 'Эта модель поддерживает только встроенные профили эквалайзера.' } else { 'This device only supports the built-in equalizer profiles.' }
        $signatureLabel = if ($Language -eq 'ru') { 'Фирменное звучание Soundcore' } else { 'Soundcore Signature' }
        $pianoLabel = if ($Language -eq 'ru') { 'Фортепиано' } else { 'Piano' }
        $p20iEq = Wait-Tree ([regex]::Escape($allProfiles))
        Save-Screenshot 'a3949-equalizer' $modelsHandle
        Check 'the P20i equalizer page lists the whole factory preset table' ($p20iEq -match [regex]::Escape($allProfiles))
        # The chip of the confirmed preset is checked, so the page shows the device's reported preset rather than a
        # requested one.
        $checkedChip = {
            param([string]$label)
            $found = $false
            $elements = @(Find-Pattern-Elements "^$([regex]::Escape($label))$" ([System.Windows.Automation.TogglePattern]::Pattern))
            foreach ($element in $elements) {
                if ($element.Current.ControlType -ne [System.Windows.Automation.ControlType]::Button) { continue }
                $pattern = $null
                if ($element.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$pattern)) {
                    $found = $pattern.Current.ToggleState -eq [System.Windows.Automation.ToggleState]::On
                }
                if ($found) { break }
            }
            $found
        }
        Check 'the confirmed factory preset is the selected chip' (& $checkedChip $signatureLabel)
        Check 'the P20i page shows the user curve is unavailable with the page''s own words' ($p20iEq -match [regex]::Escape($builtinOnly))
        Check 'the P20i page offers no editable band sliders' (-not ($p20iEq -match "Slider name='"))
        # The page's own link expands the whole 22-entry table; the Piano chip is below the collapsed cut.
        $allProfilesPattern = "^" + [regex]::Escape($allProfiles) + "$"
        Check 'the factory preset table can be expanded from the page' (Invoke-Named $allProfilesPattern)
        $expandedEq = Wait-Tree "Button name='$pianoLabel'"
        Check 'the expanded page lists a preset below the collapsed cut' ($expandedEq -match [regex]::Escape("Button name='$pianoLabel'"))
        # A chip is a checkable button: UI Automation toggles it, which runs the same action a click does, and the
        # checked chip moves only when the read-back reports the preset.
        $pianoChips = @(Find-Pattern-Elements "^$([regex]::Escape($pianoLabel))$" ([System.Windows.Automation.TogglePattern]::Pattern))
        $pianoChip = $null
        foreach ($element in $pianoChips) {
            if ($element.Current.ControlType -eq [System.Windows.Automation.ControlType]::Button) { $pianoChip = $element; break }
        }
        if ($null -ne $pianoChip) {
            $pattern = $null
            $pianoChip.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$pattern) | Out-Null
            $pattern.Toggle()
        }
        $pianoConfirmed = $false
        $deadline = (Get-Date).AddSeconds(20)
        while ((Get-Date) -lt $deadline -and -not $pianoConfirmed) {
            $pianoConfirmed = & $checkedChip $pianoLabel
            if (-not $pianoConfirmed) { Start-Sleep -Milliseconds 300 }
        }
        $p20iAfter = Dump-Tree 'P20i equalizer page after applying the Piano preset'
        Save-Screenshot 'a3949-preset-applied' $modelsHandle
        Check 'a factory preset chip can be invoked' ($null -ne $pianoChip)
        Check 'the confirmed factory preset selects its chip after the apply' $pianoConfirmed
        Check 'the applied factory preset needed no error banner' ($p20iAfter -notmatch [regex]::Escape("Button name='$retryName'"))
        # The overview's equalizer block names the confirmed profile; the chips are left behind, so the name there is
        # the confirmed factory preset and not just a chip that is always listed.
        Check 'the sidebar Overview entry opens after the preset applies' (Invoke-Named "^$overviewName$")
        $p20iOverview = Wait-Tree ([regex]::Escape($pianoLabel))
        Save-Screenshot 'a3949-preset-overview' $modelsHandle
        Check 'the confirmed factory preset is named on the overview after the chip applies' ($p20iOverview -match [regex]::Escape($pianoLabel))
        Check 'the model pages phase kept the one window and process' (($null -ne (Find-Window)) -and (-not $modelsProcess.HasExited))
        [PilotApp]::PostMessage($modelsHandle, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
        $modelsClosed = $modelsProcess.WaitForExit(20000)
        Check 'the model pages phase closes the pilot with success' ($modelsClosed -and $modelsProcess.ExitCode -eq 0)
    }
    if (-not $modelsProcess.HasExited) { $modelsProcess.Kill(); $modelsProcess.WaitForExit(5000) | Out-Null }
    Remove-Item -Recurse -Force $modelsConfig -ErrorAction SilentlyContinue
    $env:OPENSCL4_CONFIG_DIR = $configDirectory

    # --- the saved equalizer profiles and a quick preset on the same AppWindow route ---
    # The ticket's virtual scenario needs a saved profile and a quick preset driven through the ordinary window, not
    # only headlessly. The Equalizer page's import and export panels take their file paths from the debug-only #300
    # seams (`OPENSCL4_PILOT_TEST_PROFILE_IMPORT_PATH`/`..._EXPORT_PATH`); the Quick presets page is reached through
    # the Overview's own "All presets" shortcut, which the default (Standard) home-screen layout hides, so this phase
    # starts on the Full layout. Every mark it reads is derived from a confirmed snapshot: a profile row is in effect
    # only when the fresh curve matches it, and a preset card is applied only when the session confirmed its mode and
    # curve.
    $libraryConfig = Join-Path ([System.IO.Path]::GetTempPath()) ("openscl4-pilot-library-" + [guid]::NewGuid().ToString('n'))
    New-Item -ItemType Directory -Force $libraryConfig | Out-Null
    Set-Content -Path (Join-Path $libraryConfig 'openscl4-config.toml') -Value @"
language = "$Language"
tray = false
closeToTray = false
overviewLayout = "soundMode,equalizer,quickPresets,controls,comfort,spatial,power,connections,case"
"@ -Encoding utf8
    $invariant = [System.Globalization.CultureInfo]::InvariantCulture
    $importJson = '[' +
        '{"name": "' + $profileName + '", "volumeAdjustments": [' + (($profileGains | ForEach-Object { $_.ToString($invariant) }) -join ', ') + ']}, ' +
        '{"name": "' + $altProfileName + '", "volumeAdjustments": [' + (($altProfileGains | ForEach-Object { $_.ToString($invariant) }) -join ', ') + ']}]'
    Set-Content -Path (Join-Path (Get-Location) $profileImportName) -Value $importJson -Encoding utf8
    $exportPath = Join-Path (Get-Location) $profileExportName
    if (Test-Path $exportPath) { Remove-Item -Force $exportPath }
    $env:OPENSCL4_CONFIG_DIR = $libraryConfig
    $libraryProcess = Start-Process -FilePath $ExePath -ArgumentList '--desktop-pilot' -PassThru
    $libraryHandle = [IntPtr]::Zero
    for ($attempt = 0; $attempt -lt 120; $attempt++) {
        Start-Sleep -Milliseconds 250
        if ($libraryProcess.HasExited) { throw 'the library pilot exited before its window opened' }
        $script:foundWindow = [IntPtr]::Zero
        $libraryTarget = $libraryProcess.Id
        $libraryCallback = [PilotApp+EnumWindowsProc]{
            param($window, $parameter)
            $windowProcessId = 0
            [PilotApp]::GetWindowThreadProcessId($window, [ref]$windowProcessId) | Out-Null
            if ($windowProcessId -eq $libraryTarget -and [PilotApp]::IsWindowVisible($window)) {
                $title = New-Object System.Text.StringBuilder 256
                [PilotApp]::GetWindowTextW($window, $title, 256) | Out-Null
                if ($title.ToString() -like '*OpenSCL4*') { $script:foundWindow = $window; return $false }
            }
            return $true
        }
        [PilotApp]::EnumWindows($libraryCallback, [IntPtr]::Zero) | Out-Null
        if ($script:foundWindow -ne [IntPtr]::Zero) { $libraryHandle = $script:foundWindow; break }
    }
    Check 'the library phase opened its window' ($libraryHandle -ne [IntPtr]::Zero)
    Start-Sleep -Seconds 8
    if ($libraryHandle -ne [IntPtr]::Zero) {
        $window = [System.Windows.Automation.AutomationElement]::FromHandle($libraryHandle)
        $handle = $libraryHandle
        # The library page is taller than the main scenario's window: a taller window leaves most of the profile and
        # preset panel on screen, and the page is still scrolled for the part that stays below the viewport.
        $libraryScale = [PilotApp]::GetDpiForWindow($libraryHandle) / 96.0
        [PilotApp]::SetWindowPos($libraryHandle, [IntPtr]::Zero, 20, 10, [int][Math]::Round(1280 * $libraryScale) + 16, [int][Math]::Round(1040 * $libraryScale) + 40, 0x0040) | Out-Null
        Start-Sleep -Milliseconds 1000
        $words = New-Library-Words
        $libraryRetry = if ($Language -eq 'ru') { 'Повторить' } else { 'Retry' }
        $libraryNormal = if ($Language -eq 'ru') { 'Обычный' } else { 'Normal' }
        # The saved Liberty 4 Pro record opens through the test opener, exactly like the main scenario's switch.
        Check 'the library phase starts from the saved Liberty 4 Pro catalog' (Wait-Card-Action 'A3954' $connectName)
        Check 'the library phase connects the saved Liberty 4 Pro record' (Invoke-Card-Action 'A3954' $connectName)
        $libraryConnected = Wait-Tree-Condition {
            param($tree)
            ($tree -match [regex]::Escape("Liberty 4 Pro · test")) -and
            ($tree -match [regex]::Escape("Text name='$connectedLabel'")) -and
            ($tree -notmatch [regex]::Escape($savedNotConnected)) -and
            ($tree -match [regex]::Escape($demoNotConnected))
        } 25
        Check 'the library phase shows the saved record as the connected card' (($libraryConnected -match [regex]::Escape("Liberty 4 Pro · test")) -and ($libraryConnected -match [regex]::Escape("Text name='$connectedLabel'")))
        Check 'the library phase opens the saved record' (Invoke-Card-Action 'A3954' $openName)
        $null = Wait-Tree "Slider name='Sound mode|Режим звука'"
        Check 'the library phase shows the confirmed sound-mode scale' ($null -ne (Find-Slider 'Sound mode|Режим звука'))

        # The Equalizer page's transfer panel sits below the window viewport, so the scenario scrolls it into the
        # accessibility tree before using it. A control outside the viewport is not in the tree at all.
        Check 'the library phase opens the Equalizer page' (Invoke-Named "^$eqName$")
        $null = Wait-Tree 'Equalizer bands|Полосы эквалайзера'
        # The transfer panel is taller than the viewport: scroll its action into the tree, not only its heading.
        $transferTree = Scroll-Until-Tree ([regex]::Escape("Button name='$($words.openFile)'"))
        Save-Screenshot 'equalizer-transfer'
        Check 'the Equalizer page offers the wired import and export panels' (
            ($transferTree -match [regex]::Escape($words.importExport)) -and
            ($transferTree -match [regex]::Escape("Button name='$($words.openFile)'")) -and
            ($transferTree -match [regex]::Escape("Button name='$($words.paste)'")))
        Check 'the import file action can be invoked from the Equalizer page' (Invoke-Named "^$([regex]::Escape($words.openFile))$")
        $importTree = Wait-Tree ([regex]::Escape($words.importTitle)) 20
        Save-Screenshot 'equalizer-import'
        Check 'the import preview opens on the chosen profiles file' ($importTree -match [regex]::Escape($words.importTitle))
        Check 'the import preview lists both profiles' (($importTree -match [regex]::Escape($profileName)) -and ($importTree -match [regex]::Escape($altProfileName)))
        Check 'the import preview names the new profiles' ($importTree -match [regex]::Escape($words.importedLabel))
        # #345: the preview's confirm action is enabled in the accessibility tree while every profile can be used.
        Check 'the import preview is announced enabled' (($importTree -match [regex]::Escape("Button name='$($words.importButton)'")) -and -not ($importTree -match [regex]::Escape("Button name='$($words.importButton)' disabled")))
        Check 'the import preview can be confirmed' (Invoke-Named "^$([regex]::Escape($words.importButton))$")
        # The page republishes after the import and puts the note above the scrolled transfer panel, so scroll the
        # note into the tree instead of reading only the part of the page the import left on screen.
        $importedTree = Scroll-Until-Tree ([regex]::Escape($words.importNote)) 20
        Check 'the import is confirmed with its own note' ($importedTree -match [regex]::Escape($words.importNote))
        # #345: a dialog action the preview blocks is announced disabled. The same preview opened on a file whose
        # profiles cannot be used with this device draws the blocked note and a disabled import action; the state is
        # read from the accessibility tree, not from the screenshot.
        $blockedProfiles = @(
            [ordered]@{ name = $profileName; volumeAdjustments = @(0, 0, 0, 0, 0, 0, 0, 0, 0) },
            [ordered]@{ name = $altProfileName; volumeAdjustments = @(0, 0, 0, 0, 0, 0, 0, 0, 0) }
        ) | ConvertTo-Json -AsArray
        Set-Content -Path (Join-Path (Get-Location) $profileImportName) -Value $blockedProfiles -Encoding utf8
        $null = Scroll-Until-Tree ([regex]::Escape("Button name='$($words.openFile)'"))
        Check 'the import file action opens a second preview' (Invoke-Named "^$([regex]::Escape($words.openFile))$")
        $blockedTree = Wait-Tree ([regex]::Escape($words.importTitle)) 20
        Check 'the blocked preview names the unusable profiles' ($blockedTree -match 'красн|red')
        Check 'a dialog action blocked by the preview is announced disabled' ($blockedTree -match [regex]::Escape("Button name='$($words.importButton)' disabled"))
        Save-Screenshot 'equalizer-import-blocked'
        Check 'the blocked preview can be dismissed' (Invoke-Named "^$([regex]::Escape($cancelName))$")
        $null = Wait-Tree-Condition { param($tree) $tree -notmatch [regex]::Escape($words.importTitle) } 10
        # The export block fills from the same confirmed state one publication later than the note, and that
        # publication rebuilds the page under the scroll position: scroll the action into view again.
        $exportReady = Scroll-Until-Tree ([regex]::Escape("Button name='$($words.saveToFile)'")) 20
        Check 'the Equalizer page offers the wired export action after the import' ($exportReady -match [regex]::Escape("Button name='$($words.saveToFile)'"))

        # The saved rows live in the page's top aside column, so the scenario returns to the top before using them.
        Scroll-Top
        $profilesTree = Read-Tree
        Check 'the imported profiles are listed in the saved-profile panel' (($profilesTree -match [regex]::Escape($profileName)) -and ($profilesTree -match [regex]::Escape($altProfileName)))
        Check 'the import needed no error banner' ($profilesTree -notmatch [regex]::Escape("Button name='$libraryRetry'"))

        # Applying the profile sends its curve through the session; the row's applied mark and the band fields come
        # from the confirmed snapshot, so the check passes only after a fresh read-back reports the imported gains.
        Check 'the saved profile can be applied from its row' (Invoke-Named "^$([regex]::Escape($profileName))$")
        $roadConfirmed = Wait-Band-Values $words.bands $profileGains 25
        $roadTree = Wait-Tree-Condition {
            param($tree)
            $tree -match [regex]::Escape("Text name='$($words.applied)'")
        } 20
        Save-Screenshot 'equalizer-profile-applied'
        Check 'the confirmed curve matches the applied profile after the settle window' ($roadConfirmed -and (Band-Values-After-Settle $words.bands $profileGains))
        Check 'the applied profile is marked in the confirmed snapshot' (Row-Shows-Mark ("^" + [regex]::Escape($profileName) + "$") $words.applied)
        Check 'the profile application needed no error banner' ($roadTree -notmatch [regex]::Escape("Button name='$libraryRetry'"))

        # The Quick presets page: the Overview's quick-presets block names its "All presets" shortcut, which opens the
        # existing page. The preset captures the confirmed mode and the imported profile's curve; both change before
        # the card is applied, so the confirmed restore is measurable.
        Check 'the sidebar Overview entry opens the sound page' (Invoke-Named "^$overviewName$")
        $overviewTree = Scroll-Until-Tree ([regex]::Escape("Button name='$($words.allPresets)'"))
        Check 'the Overview offers the quick-presets block from the saved library' ($overviewTree -match [regex]::Escape($words.allPresets))
        Check 'the All presets shortcut opens the Quick presets page' (Invoke-Named "^$([regex]::Escape($words.allPresets))$")
        $presetsTree = Wait-Tree ([regex]::Escape($words.createPreset)) 20
        Check 'the Quick presets page opens from the Overview shortcut' ($presetsTree -match [regex]::Escape($words.createPreset))
        Check 'the Quick presets page offers the create action' (Invoke-Named "^$([regex]::Escape($words.createPreset))$")
        $createTree = Wait-Tree ([regex]::Escape($words.createDescription)) 20
        Check 'the create-preset dialog opens with its own words' ($createTree -match [regex]::Escape($words.createDescription))
        Check 'the preset name can be written into the dialog' (Set-Edit-Text $presetName)
        Check 'the create-preset dialog can be confirmed' (Invoke-Named "^$([regex]::Escape($words.create))$")
        Close-NewPresetEditor
        $createdTree = Wait-Tree "Button name='$($words.apply)'" 20
        Save-Screenshot 'preset-created'
        Check 'the created preset is listed on the Quick presets page' ($createdTree -match [regex]::Escape($presetName))
        Check 'the created preset names the Apply action' ($createdTree -match [regex]::Escape("Button name='$($words.apply)'"))
        Check 'the created preset matches the confirmed settings' ($createdTree -match [regex]::Escape($words.matches))

        # A second imported profile changes the confirmed curve, so the later preset application restores the curve
        # the preset captured instead of confirming the one already shown.
        Check 'the sidebar Equalizer entry returns for the second profile' (Invoke-Named "^$eqName$")
        $null = Wait-Tree 'Equalizer bands|Полосы эквалайзера'
        Scroll-Top
        Check 'the second saved profile can be applied from its row' (Invoke-Named "^$([regex]::Escape($altProfileName))$")
        $altConfirmed = Wait-Band-Values $words.bands $altProfileGains 25
        $null = Wait-Tree-Condition {
            param($tree)
            $tree -match [regex]::Escape("Text name='$($words.applied)'")
        } 20
        Check 'the confirmed curve follows the second applied profile' ($altConfirmed -and (Band-Values-After-Settle $words.bands $altProfileGains))
        Check 'the second applied profile is the marked one' (Row-Shows-Mark ("^" + [regex]::Escape($altProfileName) + "$") $words.applied)

        # Change the confirmed sound mode by keyboard: the preset stores the mode it was created with, so its
        # application has a measurable effect instead of a trivially matching mode.
        Check 'the sidebar Overview entry returns for the preset phase' (Invoke-Named "^$overviewName$")
        $null = Wait-Tree "Slider name='Sound mode|Режим звука'"
        Check 'the sound-mode scale can be focused for the preset change' (Focus-Slider 'Sound mode|Режим звука')
        Press-Key 0x25 5
        $modeChanged = Wait-Slider 'Sound mode|Режим звука' 6
        $modeChangedTree = Dump-Tree 'after changing the sound mode for the preset phase'
        Check 'the confirmed sound mode moves before the preset is applied' ($modeChanged -and ($modeChangedTree -match [regex]::Escape("Text name='$libraryNormal'")))

        # Apply the saved preset from its own card. The applied mark is the session's confirmed end: the card is
        # marked only after the fresh snapshot reports the preset's mode and curve.
        Check 'the sidebar Overview entry opens the preset page again' (Invoke-Named "^$overviewName$")
        $null = Scroll-Until-Tree ([regex]::Escape("Button name='$($words.allPresets)'"))
        Check 'the All presets shortcut opens the preset card again' (Invoke-Named "^$([regex]::Escape($words.allPresets))$")
        $null = Wait-Tree "Button name='$($words.apply)'"
        $presetReady = Read-Tree
        # #345: the card's action is announced enabled while the preset still offers an application...
        Check 'the preset card action is announced enabled before it is applied' (($presetReady -match [regex]::Escape("Button name='$($words.apply)'")) -and -not ($presetReady -match [regex]::Escape("Button name='$($words.apply)' disabled")))
        Check 'the saved preset can be applied from its card' (Invoke-Named "^$([regex]::Escape($words.apply))$")
        $presetApplied = Wait-Tree-Condition {
            param($tree)
            ($tree -match [regex]::Escape("Button name='$($words.applied)'")) -and
            ($tree -match [regex]::Escape($words.matches))
        } 25
        $appliedTree = Dump-Tree 'Quick presets page after applying the saved preset'
        Save-Screenshot 'preset-applied'
        Check 'the applied preset is marked in the confirmed snapshot' ($presetApplied -match [regex]::Escape("Button name='$($words.applied)'"))
        # ... and the same action, now the applied mark that cannot run again, is announced disabled.
        Check 'the applied preset card action is announced disabled' ($appliedTree -match [regex]::Escape("Button name='$($words.applied)' disabled"))
        Check 'the applied preset matches the confirmed settings' ($presetApplied -match [regex]::Escape($words.matches))
        Check 'the preset application needed no error banner' ($appliedTree -notmatch [regex]::Escape("Button name='$libraryRetry'"))

        # The session confirmed the preset's fields: the mode and the curve are read back from fresh snapshots.
        Check 'the sidebar Overview entry opens after the preset applies' (Invoke-Named "^$overviewName$")
        $restoredMode = Wait-Slider 'Sound mode|Режим звука' 11
        $restoredModeTree = Dump-Tree 'Overview after the preset applies'
        Save-Screenshot 'overview-preset-applied'
        Check 'the confirmed sound mode is restored by the applied preset' $restoredMode
        Check 'the sidebar Equalizer entry opens after the preset applies' (Invoke-Named "^$eqName$")
        $null = Wait-Tree 'Equalizer bands|Полосы эквалайзера'
        $restoredCurve = Wait-Band-Values $words.bands $profileGains 25
        $restoredCurveTree = Wait-Tree-Condition {
            param($tree)
            $tree -match [regex]::Escape("Text name='$($words.applied)'")
        } 20
        Save-Screenshot 'equalizer-preset-restored'
        Check 'the confirmed curve is restored by the applied preset' ($restoredCurve -and (Band-Values-After-Settle $words.bands $profileGains))
        Check 'the applied preset keeps the saved profile in effect' (Row-Shows-Mark ("^" + [regex]::Escape($profileName) + "$") $words.applied)

        # Export the whole saved library through the Equalizer page's own "Save to file" action, and read the written
        # release-format file back: the profiles and their gains must be the ones the import stored.
        $transferTree = Scroll-Until-Tree ([regex]::Escape("Button name='$($words.saveToFile)'"))
        Check 'the saved profiles can be exported from the Equalizer page' (Invoke-Named "^$([regex]::Escape($words.saveToFile))$")
        $exportedTree = Wait-Tree-Condition {
            param($tree)
            $tree -match [regex]::Escape($words.savedNote)
        } 20
        Save-Screenshot 'equalizer-exported'
        Check 'the export is confirmed with its own note' ($exportedTree -match [regex]::Escape($words.savedNote))
        Check 'the export wrote the chosen profiles file' (Test-Path $exportPath)
        if (Test-Path $exportPath) {
            $exportedProfiles = @(Get-Content -LiteralPath $exportPath -Raw | ConvertFrom-Json)
            Check 'the exported file carries both saved profiles' (($exportedProfiles.Count -eq 2) -and ($exportedProfiles.name -contains $profileName) -and ($exportedProfiles.name -contains $altProfileName))
            $roadExport = $exportedProfiles | Where-Object { $_.name -eq $profileName } | Select-Object -First 1
            $exportedGains = if ($null -ne $roadExport) { @($roadExport.volumeAdjustments) } else { @() }
            $gainsMatch = ($exportedGains.Count -eq $profileGains.Count)
            if ($gainsMatch) {
                for ($index = 0; $index -lt $profileGains.Count; $index++) {
                    if ($null -eq $exportedGains[$index] -or [math]::Abs([double]$exportedGains[$index] - $profileGains[$index]) -ge 0.01) { $gainsMatch = $false }
                }
            }
            Check 'the exported file carries the imported gains' $gainsMatch
        }

        # --- the shared destructive confirmations (#312) on the saved-profile and preset menus ---
        # Cancel, the close cross and confirming the action all run the same dialog shell in add_device.slint; the
        # profile and preset pages keep their own words, their own state field and their own Actions callback. The
        # profile and preset are removed after every other library check has read them.
        $deleteAction = if ($Language -eq 'ru') { 'Удалить' } else { 'Delete' }
        $moreProfileAlt = if ($Language -eq 'ru') { "Ещё для «$altProfileName»" } else { "More for `u{201C}$altProfileName`u{201D}" }
        $moreProfileRoad = if ($Language -eq 'ru') { "Ещё для «$profileName»" } else { "More for `u{201C}$profileName`u{201D}" }
        $profileDeleteTitle = if ($Language -eq 'ru') { 'Удалить профиль эквалайзера?' } else { 'Delete equalizer profile?' }
        $profileDeleteDescription = if ($Language -eq 'ru') { "Вы уверены, что хотите удалить «$altProfileName»?" } else { "Are you sure you want to delete `u{201C}$altProfileName`u{201D}?" }
        $presetDeleteTitle = if ($Language -eq 'ru') { 'Удалить пресет?' } else { 'Delete preset?' }
        $presetDeleteDescription = if ($Language -eq 'ru') { "Удалить «$presetName»? Текущие настройки устройства сохранятся." } else { "Delete `u{201C}$presetName`u{201D}? Your current device settings will be kept." }
        $morePreset = if ($Language -eq 'ru') { "Действия с пресетом «$presetName»" } else { "More actions for $presetName" }
        $profilePanelHeading = if ($Language -eq 'ru') { 'Мои профили' } else { 'My profiles' }
        $presetEmptyText = if ($Language -eq 'ru') { 'Ваш звук — в одном пресете' } else { 'Your sound, in one preset' }
        $deleteEqPagePattern = if ($Language -eq 'ru') { "Text name='Подберите профиль или настройте каждую частоту.'" } else { "Text name='Pick a profile or tune every frequency.'" }
        $deletePresetPagePattern = if ($Language -eq 'ru') { "Text name='Один пресет. Ваши настройки.'" } else { "Text name='One preset. Your settings.'" }
        $deleteDevicesPagePattern = if ($Language -eq 'ru') { "Text name='Все знакомые наушники в одном месте.'" } else { "Text name='All your familiar headphones in one place.'" }
        $deleteMyDevices = if ($Language -eq 'ru') { 'Мои устройства' } else { 'My devices' }
        $deletePresetCreatePattern = "Button name='" + [regex]::Escape($createPresetName) + "'"
        $deleteEqBottomPattern = "Button name='" + [regex]::Escape($words.openFile) + "'"
        $profileDeleteTitlePattern = "Text name='" + [regex]::Escape($profileDeleteTitle) + "'"
        $profileMoreAltPattern = "name='" + [regex]::Escape($moreProfileAlt) + "'"
        $profileAltRowPattern = "name='" + [regex]::Escape($altProfileName) + "'"
        $profilePanelPattern = "Text name='" + [regex]::Escape($profilePanelHeading) + "'"
        $profileOtherMenuPattern = "name='" + [regex]::Escape($moreProfileRoad) + "'"
        $profileOtherRowPattern = "name='" + [regex]::Escape($profileName) + "'"
        $presetDeleteTitlePattern = "Text name='" + [regex]::Escape($presetDeleteTitle) + "'"
        $presetMorePattern = "name='" + [regex]::Escape($morePreset) + "'"
        $presetTextPattern = "Text name='" + [regex]::Escape($presetName) + "'"
        $presetEmptyPattern = "Text name='" + [regex]::Escape($presetEmptyText) + "'"

        Check 'the profile menu opens the Delete profile confirmation' (Open-ConfirmDeleteDialog -MoreLabel $moreProfileAlt -DeleteLabel $deleteAction -Title $profileDeleteTitle -Description $profileDeleteDescription)
        Save-Screenshot 'delete-profile-confirm'
        Assert-ConfirmDialogLayout -Dialog 'Delete profile' -Title $profileDeleteTitle -Description $profileDeleteDescription -Action $deleteAction -FocusScreenshot 'delete-profile-confirm-focus'
        $profileCross = Invoke-Named "^$closeName$"
        $profileClosed = Wait-Tree-Confirmed -Condition {
            param($tree)
            $tree -notmatch $profileDeleteTitlePattern
        } -TimeoutSeconds 10
        Check 'the Delete profile confirmation can be closed with its cross' ($profileCross -and $profileClosed.Confirmed)
        $profileAfterClose = if ($profileClosed.Confirmed) { Wait-ScrolledTree ([regex]::Escape($moreProfileAlt)) 24 } else { $profileClosed.Tree }
        Check 'the closed Delete profile confirmation keeps the profile' ($profileClosed.Confirmed -and ($profileAfterClose -match [regex]::Escape($moreProfileAlt)))
        Check 'the profile menu opens Delete profile again' (Open-ConfirmDeleteDialog -MoreLabel $moreProfileAlt -DeleteLabel $deleteAction -Title $profileDeleteTitle -Description $profileDeleteDescription)
        Check 'Cancel can be focused in the Delete profile confirmation' (Focus-Named (Name-Pattern $cancelName))
        Press-Key 0x20
        $profileCancelled = Wait-Tree-Confirmed -Condition {
            param($tree)
            $tree -notmatch $profileDeleteTitlePattern
        } -TimeoutSeconds 10
        $profileAfterCancel = if ($profileCancelled.Confirmed) { Wait-ScrolledTree ([regex]::Escape($moreProfileAlt)) 24 } else { $profileCancelled.Tree }
        Check 'Space on Cancel closes Delete profile and keeps the profile' ($profileCancelled.Confirmed -and ($profileAfterCancel -match [regex]::Escape($moreProfileAlt)))
        Check 'the profile menu opens Delete profile for its action' (Open-ConfirmDeleteDialog -MoreLabel $moreProfileAlt -DeleteLabel $deleteAction -Title $profileDeleteTitle -Description $profileDeleteDescription)
        Check 'Cancel can be focused for the profile keyboard confirmation' (Focus-Named (Name-Pattern $cancelName))
        Press-Tab
        Start-Sleep -Milliseconds 250
        $focusedDeleteProfile = Focused-Element
        Check 'Tab reaches the Delete profile action before Enter' (($null -ne $focusedDeleteProfile) -and ($focusedDeleteProfile.Current.Name -eq $deleteAction))
        Press-Key 0x0D
        $profileDeleted = Wait-Tree-Confirmed -Condition {
            param($tree)
            $tree -notmatch $profileDeleteTitlePattern
        } -TimeoutSeconds 15
        Check 'the Delete profile confirmation closes after Enter' $profileDeleted.Confirmed
        $profileLeftTree = ''
        $profileScan = [pscustomobject]@{ Complete = $false; Tree = ''; Steps = 0; Error = 'the confirmation did not close' }
        if ($profileDeleted.Confirmed) {
            $null = Invoke-Named "^$([regex]::Escape($deleteMyDevices))$"
            $profileLeftTree = Wait-ScrolledTree $deleteDevicesPagePattern 12 15
            $null = Invoke-Named "^$([regex]::Escape($eqName))$"
            $profileScan = Read-FullPageTree -TopPattern $deleteEqPagePattern -BottomPattern $deleteEqBottomPattern
        }
        Check 'the Equalizer page reopens after Delete profile' ($profileDeleted.Confirmed -and ($profileLeftTree -match $deleteDevicesPagePattern) -and $profileScan.Complete -and ($profileScan.Tree -match $deleteEqPagePattern))
        $profilePost = Test-DeletionPostcondition -Tree $profileScan.Tree -DialogPattern $profileDeleteTitlePattern -RequiredPatterns @($deleteEqPagePattern, $profilePanelPattern, $profileOtherMenuPattern, $profileOtherRowPattern) -AbsentPatterns @($profileMoreAltPattern, $profileAltRowPattern)
        Check 'Enter on the focused Delete profile action removes the profile' ($profileScan.Complete -and $profilePost.Passed)
        Check 'the other saved profile stays after Delete profile' ($profileScan.Complete -and ($profileScan.Tree -match [regex]::Escape($moreProfileRoad)) -and ($profileScan.Tree -match [regex]::Escape($profileName)))

        Check 'the sidebar Quick presets entry opens the page for the delete phase' (Focus-Named "^$([regex]::Escape($presetsName))$")
        Press-Key 0x20
        $null = Wait-Tree ([regex]::Escape($createPresetName)) 20
        Scroll-Top
        Check 'the preset menu opens the Delete preset confirmation' (Open-ConfirmDeleteDialog -MoreLabel $morePreset -DeleteLabel $deleteAction -Title $presetDeleteTitle -Description $presetDeleteDescription)
        Save-Screenshot 'delete-preset-confirm'
        Assert-ConfirmDialogLayout -Dialog 'Delete preset' -Title $presetDeleteTitle -Description $presetDeleteDescription -Action $deleteAction -FocusScreenshot 'delete-preset-confirm-focus'
        $presetCross = Invoke-Named "^$closeName$"
        $presetClosed = Wait-Tree-Confirmed -Condition {
            param($tree)
            $tree -notmatch $presetDeleteTitlePattern
        } -TimeoutSeconds 10
        Check 'the Delete preset confirmation can be closed with its cross' ($presetCross -and $presetClosed.Confirmed)
        $presetAfterClose = if ($presetClosed.Confirmed) { Wait-ScrolledTree ([regex]::Escape($morePreset)) 24 } else { $presetClosed.Tree }
        Check 'the closed Delete preset confirmation keeps the preset' ($presetClosed.Confirmed -and ($presetAfterClose -match [regex]::Escape($morePreset)))
        Check 'the preset menu opens Delete preset again' (Open-ConfirmDeleteDialog -MoreLabel $morePreset -DeleteLabel $deleteAction -Title $presetDeleteTitle -Description $presetDeleteDescription)
        Check 'Cancel can be focused in the Delete preset confirmation' (Focus-Named (Name-Pattern $cancelName))
        $presetCancelInvoked = Invoke-Named "^$([regex]::Escape($cancelName))$"
        $presetCancelled = Wait-Tree-Confirmed -Condition {
            param($tree)
            $tree -notmatch $presetDeleteTitlePattern
        } -TimeoutSeconds 10
        Check 'the Delete preset confirmation can be cancelled' ($presetCancelInvoked -and $presetCancelled.Confirmed)
        $presetAfterCancel = if ($presetCancelled.Confirmed) { Wait-ScrolledTree ([regex]::Escape($morePreset)) 24 } else { $presetCancelled.Tree }
        Check 'the cancelled Delete preset confirmation keeps the preset' ($presetCancelled.Confirmed -and ($presetAfterCancel -match [regex]::Escape($morePreset)))
        Check 'the preset menu opens Delete preset for its action' (Open-ConfirmDeleteDialog -MoreLabel $morePreset -DeleteLabel $deleteAction -Title $presetDeleteTitle -Description $presetDeleteDescription)
        Check 'Cancel can be focused for the preset keyboard confirmation' (Focus-Named (Name-Pattern $cancelName))
        Press-Tab
        Start-Sleep -Milliseconds 250
        $focusedDeletePreset = Focused-Element
        Check 'Tab reaches the Delete preset action before Enter' (($null -ne $focusedDeletePreset) -and ($focusedDeletePreset.Current.Name -eq $deleteAction))
        Press-Key 0x0D
        $presetDeleted = Wait-Tree-Confirmed -Condition {
            param($tree)
            $tree -notmatch $presetDeleteTitlePattern
        } -TimeoutSeconds 15
        Check 'the Delete preset confirmation closes after Enter' $presetDeleted.Confirmed
        $presetLeftTree = ''
        $presetScan = [pscustomobject]@{ Complete = $false; Tree = ''; Steps = 0; Error = 'the confirmation did not close' }
        if ($presetDeleted.Confirmed) {
            $null = Invoke-Named "^$([regex]::Escape($deleteMyDevices))$"
            $presetLeftTree = Wait-ScrolledTree $deleteDevicesPagePattern 12 15
            $null = Invoke-Named "^$([regex]::Escape($presetsName))$"
            $presetScan = Read-FullPageTree -TopPattern $deletePresetPagePattern -BottomPattern $presetEmptyPattern
        }
        Check 'the Quick presets page reopens after Delete preset' ($presetDeleted.Confirmed -and ($presetLeftTree -match $deleteDevicesPagePattern) -and $presetScan.Complete -and ($presetScan.Tree -match $deletePresetPagePattern))
        $presetPost = Test-DeletionPostcondition -Tree $presetScan.Tree -DialogPattern $presetDeleteTitlePattern -RequiredPatterns @($deletePresetPagePattern, $deletePresetCreatePattern, $presetEmptyPattern) -AbsentPatterns @($presetMorePattern, $presetTextPattern)
        Check 'Enter on the focused Delete preset action removes the preset' ($presetScan.Complete -and $presetPost.Passed)
        Check 'the preset page stays after Delete preset' ($presetScan.Complete -and ($presetScan.Tree -match $presetEmptyPattern) -and ($presetScan.Tree -match $deletePresetCreatePattern))

        Check 'the library phase kept the one window and process' ([PilotApp]::IsWindowVisible($libraryHandle) -and (-not $libraryProcess.HasExited))
        [PilotApp]::PostMessage($libraryHandle, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
        $libraryClosed = $libraryProcess.WaitForExit(20000)
        Check 'the library phase closes the pilot with success' ($libraryClosed -and $libraryProcess.ExitCode -eq 0)
        $libraryLog = Join-Path $libraryConfig 'logs/openscl4.log'
        $libraryEvents = @()
        if (Test-Path $libraryLog) {
            $libraryEvents = @(Get-Content -LiteralPath $libraryLog | ForEach-Object {
                if ($_ -match 'the pilot session opened') { 'opened' }
                elseif ($_ -match 'the pilot session closed') { 'closed' }
            })
        }
        $log.Add('=== library phase session events from logs/openscl4.log ===')
        $log.Add('session events: ' + ($libraryEvents -join ','))
        Check 'the library phase opened one session at a time' (($libraryEvents -join ',') -eq 'opened,closed,opened,closed')
        Check 'the library phase released its session before the process exited' ($libraryClosed -and $libraryEvents.Count -ge 2 -and $libraryEvents[-1] -eq 'closed')
    }
    if (-not $libraryProcess.HasExited) { $libraryProcess.Kill(); $libraryProcess.WaitForExit(5000) | Out-Null }
    Remove-Item -Recurse -Force $libraryConfig -ErrorAction SilentlyContinue
    $env:OPENSCL4_CONFIG_DIR = $configDirectory

    # --- the notification area: closing hides, the second start restores, no second session appears ---
    $trayConfig = Join-Path ([System.IO.Path]::GetTempPath()) ("openscl4-pilot-tray-" + [guid]::NewGuid().ToString('n'))
    New-Item -ItemType Directory -Force $trayConfig | Out-Null
    Set-Content -Path (Join-Path $trayConfig 'openscl4-config.toml') -Value @"
language = "$Language"
tray = true
closeToTray = true
"@ -Encoding utf8
    $env:OPENSCL4_CONFIG_DIR = $trayConfig
    $trayProcess = Start-Process -FilePath $ExePath -ArgumentList '--desktop-pilot' -PassThru
    $trayHandle = [IntPtr]::Zero
    for ($attempt = 0; $attempt -lt 120; $attempt++) {
        Start-Sleep -Milliseconds 250
        if ($trayProcess.HasExited) { throw 'the tray pilot exited before it opened its window' }
        $script:foundWindow = [IntPtr]::Zero
        $trayTarget = $trayProcess.Id
        $trayCallback = [PilotApp+EnumWindowsProc]{
            param($window, $parameter)
            $windowProcessId = 0
            [PilotApp]::GetWindowThreadProcessId($window, [ref]$windowProcessId) | Out-Null
            if ($windowProcessId -eq $trayTarget -and [PilotApp]::IsWindowVisible($window)) {
                $title = New-Object System.Text.StringBuilder 256
                [PilotApp]::GetWindowTextW($window, $title, 256) | Out-Null
                if ($title.ToString() -like '*OpenSCL4*') { $script:foundWindow = $window; return $false }
            }
            return $true
        }
        [PilotApp]::EnumWindows($trayCallback, [IntPtr]::Zero) | Out-Null
        if ($script:foundWindow -ne [IntPtr]::Zero) { $trayHandle = $script:foundWindow; break }
    }
    Check 'the tray phase opened its window' ($trayHandle -ne [IntPtr]::Zero)
    Start-Sleep -Seconds 8
    [PilotApp]::PostMessage($trayHandle, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
    Start-Sleep -Seconds 3
    Check 'closing with a hosted tray keeps the app running' (-not $trayProcess.HasExited)
    Check 'closing with a hosted tray hides the window' (-not [PilotApp]::IsWindowVisible($trayHandle))
    # A second start of the same app asks the running window to show; it ends without a session of its own.
    $second = Start-Process -FilePath $ExePath -ArgumentList '--desktop-pilot' -PassThru
    $second.WaitForExit(20000) | Out-Null
    $restored = $false
    for ($attempt = 0; $attempt -lt 60; $attempt++) {
        Start-Sleep -Milliseconds 250
        if ([PilotApp]::IsWindowVisible($trayHandle)) { $restored = $true; break }
    }
    Check 'a second start restores the hidden window' $restored
    Check 'the restore kept the one process and window' (-not $trayProcess.HasExited)
    $trayLog = Join-Path $trayConfig 'logs/openscl4.log'
    $traySessionEvents = @()
    if (Test-Path $trayLog) {
        $traySessionEvents = @(Get-Content -LiteralPath $trayLog | ForEach-Object {
            if ($_ -match 'the pilot session opened') { 'opened' }
            elseif ($_ -match 'the pilot session closed') { 'closed' }
        })
    }
    $log.Add('=== tray phase session events from logs/openscl4.log ===')
    $log.Add('session events: ' + ($traySessionEvents -join ','))
    Check 'the restore opened no second session' ((($traySessionEvents -join ',') -eq 'opened'))
    if ([PilotApp]::IsWindowVisible($trayHandle)) { Save-Screenshot 'tray-restored' $trayHandle }
    # The quit item lives in the notification area, which UI Automation does not drive here; the quit path and its
    # session release are covered headlessly (`pilot::app_wiring::tests` and the pilot window tests). The harness
    # ends this phase's process itself.
    $trayProcess.Kill()
    $trayProcess.WaitForExit(5000) | Out-Null
    Remove-Item -Recurse -Force $trayConfig -ErrorAction SilentlyContinue

    # The run's own verdict: the keyboard-focus failures are separated from everything the app can control, and a
    # run whose only failures are those checks is a blocked environment rather than a passing build (it still exits
    # 1). Both the pilot phases above and the release-window scenario end through this one function.
    Complete-Run
}
finally {
    if ($process -and -not $process.HasExited) { $process.Kill(); $process.WaitForExit(5000) | Out-Null }
    # A phase that failed midway can leave its own process behind; only the harness's phases are ended here, never a
    # process another pilot started.
    foreach ($name in @('savedProcess', 'modelsProcess', 'libraryProcess', 'trayProcess', 'second', 'heroProcess', 'gridProcess', 'scaleProcess', 'devicesProcess', 'releasePageProcess', 'releaseSoundProcess', 'ringProcess', 'confirmProcess')) {
        $extra = Get-Variable -Name $name -ValueOnly -ErrorAction SilentlyContinue
        if ($null -ne $extra -and -not $extra.HasExited) {
            $extra.Kill()
            $extra.WaitForExit(5000) | Out-Null
        }
    }
    Remove-Item -Recurse -Force $configDirectory -ErrorAction SilentlyContinue
    Set-Content -Path (Join-Path $OutDir (Evidence-Name 'uia')) -Value (Scrub ($log -join "`r`n")) -Encoding utf8
    Set-Content -Path (Join-Path $OutDir (Evidence-Name 'checks')) -Value (Scrub ($checks -join "`r`n")) -Encoding utf8
    $relativeExport = Join-Path (Get-Location) "diagnostics-$Language.zip"
    if (Test-Path $relativeExport) { Remove-Item -Force $relativeExport -ErrorAction SilentlyContinue }
    # The issue URL seam file is removed after its phase, so a failed phase does not leave it behind either. The
    # release-window run sets no pilot seams, so it has no such file to remove.
    if ($env:OPENSCL4_PILOT_TEST_OPEN_URI_PATH) {
        $relativeIssue = Join-Path (Get-Location) $env:OPENSCL4_PILOT_TEST_OPEN_URI_PATH
        if (Test-Path $relativeIssue) { Remove-Item -Force $relativeIssue -ErrorAction SilentlyContinue }
    }
    # The Equalizer page's seam files are named without a machine path, the same way as the diagnostics archive.
    foreach ($relative in @($profileImportName, $profileExportName)) {
        $path = Join-Path (Get-Location) $relative
        if (Test-Path $path) { Remove-Item -Force $path -ErrorAction SilentlyContinue }
    }
}
if ($failures.Count -gt 0) { Write-Output ('FAILED: ' + ($failures -join '; ')); exit 1 }
Write-Output "PASSED: $($checks.Count) checks; evidence in $OutDir"
