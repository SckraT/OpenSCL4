# #446 W8 — Windows tray panel acceptance and Linux preservation

End-to-end acceptance of the Windows tray panel (#439–#445) on one integrated revision, plus the explicit record
of what could not be observed on this machine (Linux shell, other display scales/monitors, physical Bluetooth,
transient link states). The only product changes in this branch are none: the acceptance scripts, their tests and
this evidence are the #446 change set. One functional defect found by this acceptance was fixed in its owner branch
#445 and is part of the tested base revision; see [Defects and fixes](#defects-and-fixes).

## Revisions and build

- Base branch and PR: `codex/tray-445-wiring` (draft PR #456), base revision
  `cf9d853c93c413931d9f6b0c6e5e0da0d27f357f` (`fix(tray): resize the first shown panel to its laid-out height
(#445)`). Before that fix the same branch head was `0d622256c4917ee346c2c27e4c24e6e1fb2b94a4`; the defect found
  there is described below.
- Acceptance branch: `codex/tray-446-acceptance`; code revision tested (this branch, rebased on the W7 fix):
  `fe162d83825b69eae84953b46c84a459c80b140e` (scripts/tests/GUIDE only; later commits add only evidence/report).
  The final HEAD SHA is recorded in the PR body; a report-only commit does not change the tested code. The branch
  has three code commits: `12a0d59aa` (scenario/helpers/tests), `1b07fc62d` (pilot scenario assertion + disabled
  sections) and `fe162d838` (clean panel screenshot capture); the underlying product code is `cf9d853c9`.
- Build (from the worktree root, on the tested revision): `CARGO_TARGET_DIR` set to an isolated target directory
  outside the worktree, `CARGO_BUILD_JOBS=3`, `CARGO_INCREMENTAL=0`,
  `cargo build --locked -p openscq30-desktop --bin openscl4`.
- Binary: `openscl4.exe`, 121,550,848 bytes, SHA-256
  `2524F3BA236E1454E55B909F9BE5F602ACD2E4FA3026E53CA5EE94DE8D9A7C4A` (debug build, 2026-12-16 12:57:51 local).
  Product version 2.14.0 (windows, x86_64).
- Host: Windows 11 Pro 10.0.26300, interactive desktop, one 2560×1440 display at 125 % (120 DPI), taskbar 60 px,
  work area 2560×1380. Application content scale 100 % for the tray runs. No physical Bluetooth device was used.
- Device paths: release path uses the legacy debug demo seam `OPENSCQ30_DEMO=A3954`; modular path uses
  `--desktop-pilot` with the debug virtual responder through `OPENSCL4_PILOT_TEST_OPENER=virtual` (virtual A3954,
  and the saved A3062 and A3949 records). No hardware, socket, real adapter or system display/device setting was
  changed.

## What was added

- `scripts/tray-panel-check.ps1` — reproducible real Windows tray acceptance scenario. It launches the real built
  binary in either path, creates a quick preset through the main window (library path), hides the main window into
  the notification area (`closeToTray=true`), finds the notification-area icon with UI Automation (visible taskbar
  area or overflow flyout opened with a real chevron click), and clicks it with Win32 mouse input
  (`SetCursorPos`/`mouse_event`). It reads the panel's own window and UIA tree, the native `#32768` popup and its
  Win32 menu, uses real keyboard input (`keybd_event`) for Escape, Tab, Space and Enter, real mouse clicks for
  Open, Quit, modes and outside clicks, and real second launches. No app callback, direct process kill or fabricated
  state is accepted as an action or exit. It runs `-Mode release|pilot`, `-Language en|ru`, `-Theme light|dark`,
  `-Device A3954|A3062|A3949` (A3062/A3949 on the pilot virtual records), `-EndWith panel|menu`, `-ContentScale`.
- `scripts/tray-check-helpers.ps1` — pure, isolated rules for placement/work-area/taskbar overlap, content-fit
  against the native window, tool-window style bits, pilot session log events, text scrubbing, native menu
  evaluation and panel-tree evaluation.
- `scripts/tests/test_tray_panel_check.py` — 13 Python `unittest` tests exercising the helpers in isolated `pwsh`
  cases and asserting that the scenario parses and uses real OS input, UIA, the content-fit check and the native
  menu reader.
- `desktop/ui/GUIDE.md` — documents the tray acceptance scenario, its options, evidence names and boundaries.
- `scripts/pilot-app-check.ps1` — updated the stale pilot Settings assertion for the now-wired native tray menu
  (see Defects and fixes); no checks were removed or weakened.

## Commands and results

All interactive runs were executed sequentially on the free desktop; only harness-owned processes were ended, and
they were never force-closed to stand in for Quit.

### New tray acceptance scenario (real Windows shell + UIA, virtual/demo transport)

| Run                                                                                                                                                       | Scope                                    | Result               |
| --------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------- | -------------------- |
| `pwsh scripts/tray-panel-check.ps1 -Mode release -Language en -Theme light -OutDir .local/tray-446/final/release-en-light`                                | release demo A3954, EN light, panel Quit | **71 PASS / 0 FAIL** |
| `pwsh scripts/tray-panel-check.ps1 -Mode release -Language ru -Theme dark -OutDir .local/tray-446/final/release-ru-dark`                                  | release demo A3954, RU dark, panel Quit  | **71 PASS / 0 FAIL** |
| `pwsh scripts/tray-panel-check.ps1 -Mode pilot -Language en -Theme light -OutDir .local/tray-446/final/pilot-en-light`                                    | pilot virtual A3954, EN light, menu Quit | **73 PASS / 0 FAIL** |
| `pwsh scripts/tray-panel-check.ps1 -Mode pilot -Language ru -Theme dark -OutDir .local/tray-446/final/pilot-ru-dark`                                      | pilot virtual A3954, RU dark, menu Quit  | **73 PASS / 0 FAIL** |
| `pwsh scripts/tray-panel-check.ps1 -Mode pilot -Device A3062 -Language en -Theme light -EndWith panel -OutDir .local/tray-446/final/pilot-a3062-en-light` | pilot saved A3062, EN light, panel Quit  | **57 PASS / 0 FAIL** |
| `pwsh scripts/tray-panel-check.ps1 -Mode pilot -Device A3949 -Language ru -Theme dark -EndWith panel -OutDir .local/tray-446/final/pilot-a3949-ru-dark`   | pilot saved A3949, RU dark, panel Quit   | **53 PASS / 0 FAIL** |

Every command above used `-ExePath <isolated target>/debug/openscl4.exe` and the default `-EvidenceSet 446`. Each
run exits 0 and writes its own scrubbed `checks` and `uia` log and screenshots; the evidence files are in
`docs/evidence/446-tray-*` and `docs/images/446-tray-*`.

Observed on the final revision (all six runs, first click, no recovery path taken):

| Model / path  | First-click panel physical size    | Logical size | Batteries                            | Sound modes                                                     | Presets  |
| ------------- | ---------------------------------- | ------------ | ------------------------------------ | --------------------------------------------------------------- | -------- |
| release A3954 | 470×631 at (1759,734)-(2229,1365)  | 376×505      | Left 0 %, Right 0 %, Case 10 %       | Noise Canceling (selected), Transparency, Normal, Airplane Mode | Tray 446 |
| pilot A3954   | 470×546 at (1759,819)-(2229,1365)  | 376×437      | Left 96 %, Right 98 %, Case 100 %    | Normal, Noise Canceling (selected), Transparency                | Tray 446 |
| pilot A3062   | 470×403 at (1759,962)-(2229,1365)  | 376×322      | Battery 30 % (single device battery) | Noise Canceling, Transparency, Normal (Normal selected)         | none     |
| pilot A3949   | 470×285 at (1759,1080)-(2229,1365) | 376×228      | Left 100 %, Right 80 %               | no Sound mode section / no ANC entry                            | none     |

All six runs verify: foreground panel, `WS_EX_TOOLWINDOW` set and `WS_EX_APPWINDOW` clear (exstyle 0x190), inside
the monitor work area and above the taskbar, expected logical width after 125 % display DPI, UIA root and texts,
battery lines, mode toggles, preset state, no LDAC in the panel, no MAC/serial/path in the tree, Escape hides only
the panel, repeated real icon click hides the panel, Tab reaches every enabled panel control with focus never
leaving the app, Space switches a mode tile and confirms it, a real child-tile click switches back without closing
the panel, Enter on the focused quick preset restores the preset's confirmed mode and marks it, Open restores the
hidden main window, outside click on the main window title bar hides only the panel, second launch restores the
main window, right-click opens the native menu, Escape closes the menu, the native menu's Open item restores the
hidden main window, and the explicit Quit (panel button in four runs, native menu Quit in the two pilot A3954 runs)
ends the process with exit code 0 on its own.

Model/state specifics observed in the real UIA trees:

- **A3954 release** shows the four-mode demo state with known 0 % / 0 % / 10 % batteries (a real 0 %, distinct from
  the unknown label) and the 1–11 legacy Overview slider confirms the mode: the captured initial/final position is
  7 (Noise canceling, strength 1) and the preset mode switch returns to Noise Canceling; the fresh main window
  equals the panel-confirmed mode. **A3954 pilot** uses the virtual responder state (96/98/100 %, three modes).
- **A3062** shows its single device battery `Battery: 30 %`, three modes (no Airplane Mode), and the mode switch
  Normal → Noise Canceling → Normal is confirmed through the same mode tiles.
- **A3949** shows two battery readings and no Sound mode section at all (no ANC, no modes), no LDAC anywhere; the
  panel remains fully usable with Open and Quit. The virtual responder default reports two earbuds (Left 100 %,
  Right 80 %); the one-earbud state is not selectable through the shipped virtual opener and is covered by headless
  tests (`an_a3949_with_one_earbud_keeps_the_missing_side_unknown`, `a_one_earbud_a3949_keeps_the_confirmed_preset_but_closes_the_equalizer`
  and the tray panel battery tests).
- **Disabled tray sections** (release and pilot A3954 runs): on the Settings page the battery, sound mode and
  quick-preset tray-item checkboxes are present and LDAC is absent; turning all three off saves
  `battery = false`, `modes = false`, `presets = false` in the config without restart. Reopening the panel shows no
  battery, sound-mode or preset blocks, while the root, device card, Open and Quit remain; the reopened native menu
  loses the battery line, Sound mode and Quick presets submenus while keeping the device line, Open and Quit and
  no LDAC. Screenshots `446-tray-*-panel-sections-disabled.png` and `446-tray-*-menu-sections-disabled.png`.
- **Pilot session log**: for virtual A3954 `the pilot session opened` then `the pilot session closed` — exactly
  one opened session and one closed before exit. For A3062/A3949 (where the scenario first connects the initial
  virtual A3954 entry and then switches to the saved model card) the events are
  `opened,closed,opened,closed`: sessions never overlap and the last closes before exit. The logs checked contain
  no MAC-like address or serial. The legacy release controller emits no session lifecycle lines at the default log
  filter (its log contains only the version line); its uninterrupted connected UI state and its own process exit
  code 0 are recorded instead, and the release transport is the in-process demo device.

### Existing UIA regressions (real Windows UIA, main window)

Commands (from the worktree root, with the same `-ExePath`):

```powershell
pwsh scripts/pilot-app-check.ps1 -Language en -EvidenceSet 446 -ExePath <isolated target>/debug/openscl4.exe -OutDir .local/tray-446/final/pilot-en
pwsh scripts/pilot-app-check.ps1 -Language ru -EvidenceSet 446 -ExePath <isolated target>/debug/openscl4.exe -OutDir .local/tray-446/final/pilot-ru
pwsh scripts/pilot-app-check.ps1 -Language en -ReleaseWindow -EvidenceSet 446 -ExePath <isolated target>/debug/openscl4.exe -OutDir .local/tray-446/final/release-en
pwsh scripts/pilot-app-check.ps1 -Language ru -ReleaseWindow -EvidenceSet 446 -ExePath <isolated target>/debug/openscl4.exe -OutDir .local/tray-446/final/release-ru
```

| Run        | Result                                                                  |
| ---------- | ----------------------------------------------------------------------- |
| pilot EN   | **894 PASS / 0 FAIL** (`KEYBOARD-FOCUS-FAIL=0`, `OTHER-FAIL=0`), 1080 s |
| pilot RU   | **894 PASS / 0 FAIL**, 1075 s                                           |
| release EN | **331 PASS / 0 FAIL**, 589 s                                            |
| release RU | **766 PASS / 0 FAIL**, 1062 s                                           |

### Local gates on the tested revision

- `cargo fmt --all --check` — exit 0.
- `cargo test --locked -p openscq30-lib -p openscq30-desktop` — exit 0; 14 test binaries, **1059 passed, 0
  failed, 2 ignored** (the two ignored lib doctests; per-suite lines in `.local/tray-446/final/cargo-test.log`).
- `cargo clippy --locked -p openscq30-lib -p openscq30-desktop --all-targets -- -D warnings` — exit 0.
- `cargo build --locked -p openscq30-desktop --bin openscl4` — exit 0. The binary used for all UIA/regression runs
  is 121,550,848 bytes, SHA-256
  `2524F3BA236E1454E55B909F9BE5F602ACD2E4FA3026E53CA5EE94DE8D9A7C4A` (built 2026-12-16 12:57:51 from the same
  source revision). A final rebuild after the gates, same source revision, produced 121,550,848 bytes, SHA-256
  `FEF77D4A7744F5F81B5507D5BFB753019F53254BF711E942F6293934C484FBBF` (debug build metadata changes with the
  rebuild); no source line differs between the two builds.
- `python -B -m unittest discover -s scripts/tests` — **Ran 141 tests, OK** (128 before + 13 new
  `test_tray_panel_check.py`; includes the updated `test_uia_delete_confirmation.py`, 15 tests OK).
- `python -B scripts/model_parity_surfaces.py --check` — `model parity surface gate: green`.
- `git diff --check` — exit 0.
- PowerShell parser (`System.Management.Automation.Language.Parser::ParseFile`) on
  `scripts/tray-panel-check.ps1`, `scripts/tray-check-helpers.ps1`, `scripts/pilot-app-check.ps1`,
  `scripts/uia-postconditions.ps1` — 0 errors.
- Prettier 3.9.10 (`prettier --check desktop/ui/GUIDE.md docs/evidence/446-tray-panel-acceptance.md`) — _checked
  before commit_.

### CI on the final branch SHA

On `14f6a1ba0e0012109ac499b0bef86632d03292f8` (the pushed code+evidence revision; product source unchanged from
`fe162d838`), GitHub Actions `pull_request` runs all succeeded:

- lint `49792249450` — success (clippy, documentation, format-check, shellcheck):
  <https://github.com/SckraT/OpenSCL4/actions/runs/49792249450>
- test `49792249525` — success (Linux Rust tests under `dbus-run-session`):
  <https://github.com/SckraT/OpenSCL4/actions/runs/49792249525>
- test windows `49792249455` — success:
  <https://github.com/SckraT/OpenSCL4/actions/runs/49792249455>

The Linux CI run is the available check of the preserved Linux code paths; it is not presented as a live Linux
desktop/StatusNotifier observation (see the limitations).

## Requirement map (#446)

| #446 requirement                                                                                                                                            | Where/how verified                                                                                                                                                                                                                                                                                                                                                                                       | Result                                                                         | Evidence kind                                                                                 |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------- |
| Extend `pilot-app-check.ps1` or add an isolated scenario per `desktop/ui/GUIDE.md`; real release demo path and modular `--desktop-pilot` with virtual A3954 | `scripts/tray-panel-check.ps1` added and documented in `desktop/ui/GUIDE.md`; six runs above                                                                                                                                                                                                                                                                                                             | PASS                                                                           | Real Windows UIA + OS input; release demo / pilot virtual transport                           |
| Real left click on tray icon, panel appears; repeated click hides; Esc and outside click hide only the panel; child click does not close                    | All six runs: `Get-TrayIcon` (taskbar/overflow), real `Click`, panel windows/UIA, SendInput-equivalent Win32 `mouse_event`; Escape/ outside/titlebar click checks                                                                                                                                                                                                                                        | PASS                                                                           | Real Windows shell/UIA; real mouse/keyboard input                                             |
| Right click gives native Windows menu; items present (device/status/battery, modes/presets when available); no LDAC in Windows menu; close menu             | All six runs: real right click, `#32768` popup of app pid, `MN_GETHMENU`/`GetMenuStringW` tree, screenshots `*-menu.png`, Escape close; negative LDAC check                                                                                                                                                                                                                                              | PASS                                                                           | Real Windows native menu via Win32 API (+UIA popup identity); UIA exposes popup as empty Pane |
| Tab and keyboard activation (Space/Enter), visible focus, accessible names/roles/states                                                                     | Tab walk over all enabled controls in each run, focus screenshots `*-panel-focus.png`; mode Space and preset Enter checks; panel UIA trees with TogglePattern                                                                                                                                                                                                                                            | PASS                                                                           | Real Windows UIA + real keyboard; focused states observed live                                |
| “Open OpenSCL4” button and menu item restore/show main window; second app launch restores it; explicit Quit terminates app normally                         | Panel Open and native menu Open checks in every run; second launch check in every run; explicit panel/menu Quit exit code 0 in every run (not force-killed)                                                                                                                                                                                                                                              | PASS                                                                           | Real Windows UI/mouse/keyboard + process exit code                                            |
| Logs confirm one session until exit and transport release after exit                                                                                        | Pilot runs: exact `opened,closed` (A3954) or alternating sequential pairs (A3062/A3949), final closed before exit; release log has no lifecycle lines (noted limitation)                                                                                                                                                                                                                                 | PASS (pilot), limitation (release log)                                         | Pilot app log; real process exit                                                              |
| Battery, mode switch with return, preset applied while main window hidden; fresh main window agrees                                                         | All A3954 runs: initial slider vs fresh Overview slider after Open; mode switch Normal/Noise Canceling and back; preset Enter while hidden restores Noise Canceling and marks preset; A3062 single battery; A3949 two batteries                                                                                                                                                                          | PASS                                                                           | Real UIA over states; virtual/demo transport; virtual controls are device confirmations       |
| No LDAC in panel/tray menu while LDAC stays on supported device page; disabled sections apply without restart                                               | Panel/menu trees and selected-settings scans have no LDAC; pilot/release main UIA regressions include Sound and effects LDAC page; disabled battery/modes/presets toggles saved off and panel/menu lose only those sections live                                                                                                                                                                         | PASS                                                                           | Real Windows UIA; native menu API; live Settings interaction                                  |
| A3062, A3954, A3949 virtual scenarios: one earbud / unsupported modes / no ANC on A3949 / EQ preservation A3062                                             | A3954/A3062/A3949 tray runs above; A3949 has no modes/ANC; A3062 single battery/3 modes; existing pilot 10d model phase drives A3062 Sound mode page and A3949 factory profiles; session tests (`live_eq_presets`, `a3062_equalizer_capture`, `a3027_family_replay` etc.) cover A3062 EQ preservation. One-earbud state covered headlessly (virtual responder always reports both earbuds)               | PASS (observed); headless-only for one-earbud and EQ-preservation assertion    | Real UIA for panel states; virtual transport; headless/session tests                          |
| EN/RU, light/dark themes                                                                                                                                    | Tray runs matrix above (release EN light, RU dark; pilot EN light, RU dark; model runs EN light / RU dark); UIA labels asserted in both languages, screenshots in both themes                                                                                                                                                                                                                            | PASS                                                                           | Real Windows UIA + screenshots                                                                |
| 100/125/150/200 % scaling, long strings/navigation, work-area boundaries, multiple monitors                                                                 | Real host only 125 % Windows DPI (120 DPI) and app content scale 100 % in tray runs; long strings/navigation and 125 % content scale in headless/visual suite; 100/110/125 app scales in existing UIA regressions; 100/150/200 %, 200 % smaller display, negative second-monitor coordinates, anchor edge flips, clamping and reflow covered by W2 `tray_window::placement` tests and W3 component tests | PASS for observed 125 %; other scales/multi-monitor headless-only (limitation) | Real Windows at 125 %; headless/table geometry                                                |
| Linux: registration, close-to-tray, restore, quit, no-host contract #268 preserved; no compile-as-proof                                                     | No Linux shell runtime available locally (no WSL distro beyond dormant docker-desktop, Docker daemon pipe absent, no `dbus-daemon`/Xvfb). Verified by Linux CI `test` workflow (`dbus-run-session` full workspace tests) and untouched Linux code (`linux_tray.rs`, `tray_window` cfg); branch diff changes no product Rust/Linux behavior. Shell behavior itself not observed locally                   | CI only; shell behavior not observed locally                                   | CI Linux tests; static cross-platform/headless only                                           |
| Evidence: reproducible commands, source SHA, binary hash, clean logs/screenshots, scripts tests; multi-platform/CI results                                  | This report, `docs/evidence/446-tray-*`, `docs/images/446-tray-*`, `scripts/tests/test_tray_panel_check.py` (13 tests), local gates and CI links; logs scrubbed, screenshots are exact app-window crops                                                                                                                                                                                                  | PASS                                                                           | Evidence/report                                                                               |

## Defects and fixes

1. **First tray click opened a clipped panel (found by this acceptance; fixed in #445).** On the previous W7 head
   `0d622256c4917ee346c2c27e4c24e6e1fb2b94a4` (binary 121,544,192 bytes, SHA-256
   `3C8EB1B9750F80AB8BD7102A584C5FA75F774032146FAE704EBA54C66A63EF50`) real tray clicks on both release and pilot
   paths opened the panel at `470×195` physical pixels (376×156 logical) while its laid-out content was
   `470×632`/`470×450` (UIA root text rect extended to y=1801/1620 against a window bottom of 1365/1283), clipping
   modes, presets and the Open/Quit footer on first show; only a hide/reopen showed the full panel. The cause was
   the hidden Slint window reporting the pre-layout minimum height before its first show; the W7 host used that
   stale size for W2 placement. W7 fixed it in
   `cf9d853c93c413931d9f6b0c6e5e0da0d27f357f` (`fix(tray): resize the first shown panel to its laid-out height
(#445)`) with regression tests `the_first_show_resizes_a_stale_hidden_layout_height_to_the_laid_out_panel` and
   `the_laid_out_first_show_still_caps_to_the_confirmed_work_area_height`. Rebuilt and repeated on this branch:
   every first click now reports `fits=True` with the full heights in the table above and all six tray runs pass
   71/71, 71/71, 73/73, 73/73, 57/57, 53/53. The failure is recorded in the script's own check name
   `the first left click opens the panel at the height its content needs` (which failed on the old SHA and passes
   on the fixed one).
2. **Stale pilot Settings assertion after W7 wiring (test maintenance in this branch).** `pilot-app-check.ps1`
   still asserted that the pilot with the icon on offers no tray-item choices (“it has no menu for”), reflecting
   the pre-W7 W4 state. With #445 the pilot native menu and tray-item settings are wired, so the check failed on the
   fixed revision (`FAIL the pilot with the icon on offers no tray-menu choices it has no menu for`). The scenario
   now scrolls the Settings page to the tray-item rows and positively asserts the battery, sound mode and quick
   preset checkboxes are present while LDAC remains absent; it refocuses the notification-area Toggle before
   turning the icon off. No assertion was removed or loosened. Python source test `test_uia_delete_confirmation.py`
   remains green.
3. **Previously reported local 9-FAIL breadcrumb geometry run** did not reproduce in the final pilot EN run: the
   only failure before the stale-assertion fix above was that assertion; all content/geometry checks passed.

## What is not verified / unavailable

- **Linux shell runtime (#277).** This machine has no usable Linux runtime: `wsl -l -q` lists only the dormant
  `docker-desktop` utility distro, `docker version` cannot reach the daemon pipe (`dockerDesktopLinuxEngine`
  missing), and `dbus-daemon`/`Xvfb`/`podman` are absent. StatusNotifier registration, Linux tray menu behavior,
  close-to-tray and no-host fallback are therefore not observed locally. Linux CI (`test` workflow with
  `dbus-run-session`) is the available check for the preserved Linux code paths; a green compile/CI is not presented
  as proof of real Linux desktop behavior. Nothing in this branch changes product code on Linux or Windows.
- **Physical Bluetooth, real devices, packaging (#275/#277).** All device states come from the debug demo device
  or virtual responders; no real hardware write/read, link-loss recovery on a radio, or package/release artifact
  was exercised.
- **Other display scales and monitors.** The real host has one 2560×1440 display at 125 % (120 DPI). Windows
  display scales 100/150/200 %, mixed-DPI transitions, negative coordinates on a second monitor and multiple
  monitors are covered by W2 table/headless geometry tests and W3 component tests, not by real desktop placement.
  Application content scale was 100 % in tray runs; 100/110/125 % content scale and 800×600/1280×820 main-window
  geometry are exercised by the existing UIA regressions.
- **Transient protocol states on the desktop.** Pending/pending-selected, partial/unavailable/interrupted preset
  notices, link loss/recovery and mid-session target switching cannot be produced deterministically through the
  shipped virtual opener/real UI; they are covered by W1/W3/W5/W6/W7 headless and software-rendered tests (for
  example `the_view_and_appearance_reach_the_panel_and_its_own_theme_globals`,
  `a_fieldless_interrupted_reason_is_drawn_in_en_and_ru_at_100_and_125_percent`, the `tray_panel` state tests and
  the `app::tray_panel` tests) and by `docs/images/441-*` component screenshots, not by live desktop screenshots.
  Real UIA in this acceptance verifies the confirmed states and live transitions that the virtual responders can
  produce (mode switch and return, preset apply, disabled sections, model state, Open/Quit).
- **Native menu accessibility representation.** On this Windows build the `#32768` native popup is exposed to UIA
  as a Pane with zero descendants; the scenario confirms its ownership/foreground window through UIA and reads the
  actual menu items with the documented Win32 menu API, clicks top-level Open/Quit with real mouse coordinates and
  screenshots the popup. Submenu items (`Sound mode`, `Quick presets` modes/presets) are read from the real HMENU
  and their panel actions are exercised live; the submenu items themselves were not clicked via the native menu in
  this run (covered by W7 headless menu routing tests).
- **Release log lifecycle lines.** The legacy release controller does not emit session-open/closed lines at the
  default info filter, so the single-session/transport-release log assertion applies to the modular pilot runs;
  release behavior is evidenced by uninterrupted connected UI state and its own clean process exit.

## Evidence files

- Tray logs (checks and scrubbed UIA/observation logs):
  `docs/evidence/446-tray-release-en-light-{checks,uia}.txt`,
  `docs/evidence/446-tray-release-ru-dark-{checks,uia}.txt`,
  `docs/evidence/446-tray-pilot-en-light-{checks,uia}.txt`,
  `docs/evidence/446-tray-pilot-ru-dark-{checks,uia}.txt`,
  `docs/evidence/446-tray-pilot-a3062-en-light-{checks,uia}.txt`,
  `docs/evidence/446-tray-pilot-a3949-ru-dark-{checks,uia}.txt`.
- Tray screenshots (`docs/images/446-tray-*.png`): per run `panel-open` (full first-click panel),
  `panel-focus` (keyboard focus ring), `panel-mode-switched`, `panel-preset-applied`, `panel-reopened`,
  `panel-sections-disabled`, `menu` and `menu-sections-disabled`, `main-after-open` and
  `main-after-menu-open`, `preset-created` (A3954). Names follow the log's `saved ...` lines.
- Existing UIA regression evidence: `docs/evidence/446-app-check-{en,ru}-{checks,uia}.txt` (pilot) and
  `docs/evidence/446-release-app-check-{en,ru}-{checks,uia}.txt` (release) with the corresponding
  `docs/images/446-*.png` screenshots (326 PNGs in total for tray and regression runs, about 41 MB).
- Pre-fix defect reproduction log (scrubbed, old revision `0d622256c`):
  `docs/evidence/446-pre-fix-first-show-0d622256c.txt` (release EN light) and the matching pilot run detail in
  this report; kept separately from the final evidence set.
