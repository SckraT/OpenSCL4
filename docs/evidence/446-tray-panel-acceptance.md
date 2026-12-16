# #446 W8 — Windows tray panel acceptance and Linux preservation

End-to-end acceptance of the Windows tray panel (#439–#445) on one integrated revision, plus the explicit record
of what could not be observed on this machine (Linux shell, other display scales/monitors, physical Bluetooth,
transient link states). The only product changes in this branch are none: the acceptance scripts, their tests,
GUIDE wording and this evidence are the #446 change set. One functional defect found by this acceptance was fixed in
its owner branch #445 and is part of the tested base revision; see [Defects and fixes](#defects-and-fixes).

## Revisions and build

- Base branch and PR: `codex/tray-445-wiring` (draft PR #456), base revision
  `cf9d853c93c413931d9f6b0c6e5e0da0d27f357f` (`fix(tray): resize the first shown panel to its laid-out height
(#445)`). Before that fix the same branch head was `0d622256c4917ee346c2c27e4c24e6e1fb2b94a4`; the defect found
  there is described below.
- Acceptance branch: `codex/tray-446-acceptance`. The first acceptance revision was `fe162d838`; after round-1 of
  the PR #463 review the scripts/tests/GUIDE were strengthened in
  `41ec7d6b49042a5ef12945cb35d0be614cc75dce` with evidence/report `1d77d5fe8c16ad6e2ef4a9de925f7eea48afff0c` and a
  report-only CI commit `786bde9bec05459cc9efd22cbd5b1c6b3b226995`. After round-2 review the scripts/tests were
  further adjusted in `49fe35486b33a9eddf11513ae1d20f82a991b77a` (positive A3062 LDAC page checks, removal of the
  unused `forcedTermination` state, retry for the tray-settings save). Product Rust code is still `cf9d853c9`,
  unchanged. The evidence/report commit on top changes only `docs/`; the PR body records the exact checked code
  SHA, evidence SHA and CI statuses.
- Build (from the worktree root, on the tested revision): `CARGO_TARGET_DIR` set to an isolated target directory
  outside the worktree, `CARGO_BUILD_JOBS=3`, `CARGO_INCREMENTAL=0`,
  `cargo build --locked -p openscq30-desktop --bin openscl4`.
- Binary: `openscl4.exe`, 121,550,848 bytes. The six regenerated tray runs used SHA-256
  `FEF77D4A7744F5F81B5507D5BFB753019F53254BF711E942F6293934C484FBBF` (final rebuild, 2026-12-16 15:00:50, 2.14.0
  windows x86_64). The four existing UIA regression runs were made earlier on the same source revision with a
  previous build (121,550,848 bytes, SHA-256
  `2524F3BA236E1454E55B909F9BE5F602ACD2E4FA3026E53CA5EE94DE8D9A7C4A`); debug build metadata differs, no source
  line differs. No Rust source was changed for the review fixes.
- Host: Windows 11 Pro 10.0.26300, interactive desktop, one 2560×1440 display at 125 % (120 DPI), taskbar 60 px,
  work area 2560×1380. Application content scale 100 % for the tray runs. No physical Bluetooth device was used.
- Device paths: release path uses the legacy debug demo seam `OPENSCQ30_DEMO=A3954`; modular path uses
  `--desktop-pilot` with the debug virtual responder through `OPENSCL4_PILOT_TEST_OPENER=virtual` (virtual A3954,
  and the saved A3062 and A3949 records). No hardware, socket, real adapter or system display/device setting was
  changed.

## What was added

- `scripts/tray-panel-check.ps1` — reproducible real Windows tray acceptance scenario. It launches the real built
  binary in either path, creates a quick preset through the main window (A3954 runs), hides the main window into
  the notification area (`closeToTray=true`), finds the notification-area icon with UI Automation (visible taskbar
  area or overflow flyout opened with a real chevron click), and clicks it with Win32 mouse input
  (`SetCursorPos`/`mouse_event`). It reads the panel's own window and UIA tree, the native `#32768` popup and its
  Win32 menu, uses real keyboard input (`keybd_event`) for Escape, Tab, Space and Enter, real mouse clicks for
  Open, Quit, modes and outside clicks, and real second launches. No app callback, direct process kill or fabricated
  state is accepted as an action or exit. It runs `-Mode release|pilot`, `-Language en|ru`, `-Theme light|dark`,
  `-Device A3954` (either mode) or `-Device A3062|A3949` only with `-Mode pilot` (their saved virtual records),
  `-EndWith panel|menu` and `-ContentScale 100|110|125`.
- `scripts/tray-check-helpers.ps1` — pure, isolated rules for placement/work-area/taskbar overlap, content-fit
  against the native window, rectangle overlap for shell tooltip detection, tool-window style bits, pilot session
  log events, natural Quit outcome, text scrubbing, native menu evaluation and panel-tree evaluation.
- `scripts/tests/test_tray_panel_check.py` — 17 Python `unittest` tests exercising the helpers in isolated `pwsh`
  cases and asserting that the scenario parses and uses real OS input, UIA, the content-fit check, the native menu
  reader, strict empty-preset handling, rectangle overlap, natural-quit outcome and scrubbing.
- `desktop/ui/GUIDE.md` — documents the tray acceptance scenario, its options, evidence names and boundaries.
- `scripts/pilot-app-check.ps1` — updated the stale pilot Settings assertion for the now-wired native tray menu
  (see Defects and fixes); no checks were removed or weakened.

## Commands and results

All interactive runs were executed sequentially on the free desktop; only harness-owned processes were ended, and
they were never force-closed to stand in for Quit.

### New tray acceptance scenario (real Windows shell + UIA, virtual/demo transport)

| Run                                                                                                                                                       | Scope                                    | Result               |
| --------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------- | -------------------- |
| `pwsh scripts/tray-panel-check.ps1 -Mode release -Language en -Theme light -OutDir .local/tray-446/final/release-en-light`                                | release demo A3954, EN light, panel Quit | **77 PASS / 0 FAIL** |
| `pwsh scripts/tray-panel-check.ps1 -Mode release -Language ru -Theme dark -OutDir .local/tray-446/final/release-ru-dark`                                  | release demo A3954, RU dark, panel Quit  | **77 PASS / 0 FAIL** |
| `pwsh scripts/tray-panel-check.ps1 -Mode pilot -Language en -Theme light -OutDir .local/tray-446/final/pilot-en-light`                                    | pilot virtual A3954, EN light, menu Quit | **78 PASS / 0 FAIL** |
| `pwsh scripts/tray-panel-check.ps1 -Mode pilot -Language ru -Theme dark -OutDir .local/tray-446/final/pilot-ru-dark`                                      | pilot virtual A3954, RU dark, menu Quit  | **78 PASS / 0 FAIL** |
| `pwsh scripts/tray-panel-check.ps1 -Mode pilot -Device A3062 -Language en -Theme light -EndWith panel -OutDir .local/tray-446/final/pilot-a3062-en-light` | pilot saved A3062, EN light, panel Quit  | **60 PASS / 0 FAIL** |
| `pwsh scripts/tray-panel-check.ps1 -Mode pilot -Device A3949 -Language ru -Theme dark -EndWith panel -OutDir .local/tray-446/final/pilot-a3949-ru-dark`   | pilot saved A3949, RU dark, panel Quit   | **54 PASS / 0 FAIL** |

Every command above used `-ExePath <isolated target>/debug/openscl4.exe` and the default `-EvidenceSet 446`. Each
run exits 0 and writes its own scrubbed `checks` and `uia` log and screenshots; the evidence files are in
`docs/evidence/446-tray-*` and `docs/images/446-tray-*`. All six runs were regenerated with the final script
`49fe35486` so logs, checks, screenshots, counts and report match that script revision.

Observed on the final revision (all six runs, first click, no recovery path taken):

| Model / path  | First-click panel physical size    | Logical size | Batteries                            | Sound modes                                                     | Presets  |
| ------------- | ---------------------------------- | ------------ | ------------------------------------ | --------------------------------------------------------------- | -------- |
| release A3954 | 470×631 at (1759,734)-(2229,1365)  | 376×505      | Left 0 %, Right 0 %, Case 10 %       | Noise Canceling (selected), Transparency, Normal, Airplane Mode | Tray 446 |
| pilot A3954   | 470×546 at (1759,819)-(2229,1365)  | 376×437      | Left 96 %, Right 98 %, Case 100 %    | Normal, Noise Canceling (selected), Transparency                | Tray 446 |
| pilot A3062   | 470×403 at (1759,962)-(2229,1365)  | 376×322      | Battery 30 % (single device battery) | Noise Canceling, Transparency, Normal (Normal selected)         | none     |
| pilot A3949   | 470×285 at (1759,1080)-(2229,1365) | 376×228      | Left 100 %, Right 80 %               | no Sound mode section / no ANC entry                            | none     |

All six runs verify the common panel contract: foreground panel after the real click, `WS_EX_TOOLWINDOW` set and
`WS_EX_APPWINDOW` clear (exstyle 0x190), inside the monitor work area and above the taskbar, expected logical width
after the host's 125 % display DPI, UIA root/device/battery lines, the model's supported mode tiles (and no
unsupported modes or no mode section for A3949), no empty Quick presets group on models without saved presets, no
LDAC entry in the panel, no MAC-like address or drive path in the tree, Escape hides only the panel, repeated real
icon click hides the panel, Tab reaches every enabled panel control with focus never leaving the app, Open restores
the hidden main window, outside click on the main window title bar hides only the panel, second launch restores the
main window, right-click opens the native menu with the expected device/battery/mode/preset entries and Open/Quit,
Escape closes the menu, the native menu's Open item restores the hidden main window, and the explicit Quit (panel
button in four runs, native menu Quit in the two pilot A3954 runs) ends the process naturally with exit code 0.
Each run also checks the enabled plan for its model: A3954 runs exercise Space on a mode tile, a real child-tile
click back, Enter on the quick preset, the fresh main-window state, the supported device LDAC control on Overview
and Sound and effects, and disabled tray-item sections. A3062 exercises mode tiles (no preset exists) and its
positive LDAC controls on Overview and Sound and effects; there is no disabled-sections phase for A3062. A3949 has
no mode or preset controls and no LDAC feature; the common checks (including no LDAC anywhere in the tray) apply.

Model/state specifics observed in the real UIA trees:

- **A3954 release** shows the four-mode demo state with known 0 % / 0 % / 10 % batteries (a real 0 %, distinct from
  the unknown label) and the 1–11 legacy Overview slider confirms the mode. Initial pre-hide slider is 7 (Noise
  canceling, strength 1). After the preset is applied while the main window is hidden (Noise Canceling restored),
  the panel is deliberately switched to **Normal** and left there before Open; the fresh main window then reads
  slider **6** (Normal), different from the pre-hide 7 — a real state change in the main window, not a 7=7
  comparison. **A3954 pilot** uses the virtual responder state (96/98/100 %, three modes), initial slider **11**,
  and after applying the preset and switching to Normal the fresh main window reads **6** (not the initial 11).
- **A3954 LDAC on the supported device pages (both release and pilot runs):** on Overview the UIA tree contains an
  enabled `Button name='LDAC'` quick toggle (release `toggle=Off`, pilot `toggle=On`); after opening **Sound and
  effects** from the sidebar the page shows the localized LDAC explanation note, a `Text name='LDAC'` and an
  enabled `Button name='LDAC'` toggle (release Off, pilot On). Positive checks and screenshots `*-ldac-page.png`
  are in every A3954 run. The panel, the native tray menu and the Windows tray-item settings contain no LDAC entry
  at all (including after disabling tray sections, where the Settings page still has no `CheckBox name='LDAC'`).
- **A3062 supports LDAC and is checked positively too (EN light run):** after Open restores the main window, the
  scenario opens the Overview page and UIA shows an enabled `Button name='LDAC'` quick toggle (`toggle=Off`); it
  then opens **Sound and effects**, which shows the localized LDAC note, `Text name='LDAC'` and an enabled
  `Button name='LDAC'` toggle (`toggle=Off`). Both positive checks pass and `446-tray-pilot-a3062-en-light-ldac-page.png`
  is saved. A3062 shows its single device battery `Battery: 30 %`, three modes (no Airplane Mode), and has no quick
  preset: Space on the focused Noise Canceling tile switches from Normal, a real child-tile click on Normal returns,
  and the panel stays open. A3062 has no preset/Enter/disabled-sections checks; it does run the positive LDAC page
  checks above and the tray panel/menu still carry no LDAC entry.
- **A3949** has no LDAC feature and shows two battery readings and no Sound mode section at all (no ANC, no modes);
  the panel remains fully usable with Open and Quit, Tab walks its Open and Quit controls, and the panel and native
  menu carry no LDAC entry (the Settings tray-item phase is not run for A3949). No positive LDAC page check is run
  for A3949 because the device does not support LDAC. The virtual responder default reports two earbuds (Left
  100 %, Right 80 %). The
  **one-earbud A3949 case is not reproducible through the shipped virtual opener/UIA**: the opener starts the
  static captured `VirtualA3949` responder and there is no env or UI seam to report one earbud; it remains covered
  only by headless tests
  (`an_a3949_with_one_earbud_keeps_the_missing_side_unknown`,
  `a_one_earbud_a3949_keeps_the_confirmed_preset_but_closes_the_equalizer` and the tray panel battery tests), so
  that part of the #446 criterion is **not closed end-to-end** here.
- **Disabled tray sections** (release and pilot A3954 runs only): on the Settings page the battery, sound mode
  and quick-preset tray-item checkboxes are present and LDAC is absent; turning all three off saves
  `battery = false`, `modes = false`, `presets = false` in the config without restart. Reopening the panel shows no
  battery, sound-mode or preset blocks, while the root, device card, Open and Quit remain; the reopened native menu
  loses the battery line, Sound mode and Quick presets submenus while keeping the device line, Open and Quit and
  no LDAC. Screenshots `446-tray-*-panel-sections-disabled.png` and `446-tray-*-menu-sections-disabled.png`.
- **Pilot session log**: for virtual A3954 `the pilot session opened` then `the pilot session closed` — exactly
  one opened session and one closed before exit. For A3062/A3949 (where the scenario first connects the initial
  virtual A3954 entry and then switches to the saved model card) the events are
  `opened,closed,opened,closed`: sessions never overlap and the last closes before exit. The logs checked contain
  no MAC-like address. **Release log**: with `RUST_LOG=openscq30_lib::api::connection::session=debug` (an existing
  env filter, no product change) the release log records exactly one
  `DEBUG openscq30_lib::api::connection::session: installed a new transport generation=1` line for the uninterrupted
  demo session. The legacy controller emits no session opened/closed or transport-release line; its own natural
  exit with code 0 is the additional release evidence, and "transport released after exit" remains not directly
  logged on the release path (see limitations).

- **Clean panel screenshots:** the tray hover tooltip is a separate `Xaml_WindowedPopupClass` window titled
  `PopupHost` (rect 2114,1304–2346,1375 on this host) that can appear about a second after hovering the icon even
  after the pointer leaves. `Park-PanelCursor` now moves the pointer into the panel margin, waits past that delay,
  polls the visible shell popup windows overlapping the panel and retries; every run records
  `shell tooltip popups overlapping the panel before the panel-open capture: 0` and asserts it. All six regenerated
  `*-panel-open.png` images were also inspected: the full footer with Open and Quit is visible and no tooltip
  overlaps any of them.

### Existing UIA regressions (real Windows UIA, main window) — unchanged logs from the base acceptance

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

These four logs and screenshots are from the unchanged `scripts/pilot-app-check.ps1` (the only scenario change was
made before they were generated). Their relation to LDAC is limited: the pilot log contains `Button name='LDAC'`
only in device quick toggles on Overview, and the release regression log contains no LDAC control; neither log
navigates to the Sound and effects LDAC page. The positive Sound-and-effects LDAC evidence is therefore the explicit
checks and `ldac-page` screenshots in the four A3954 and one A3062 tray runs above (five runs), not these regression
logs.

### Local gates on the tested revision

- `cargo fmt --all --check` — exit 0. No Rust source changed in the review fixes; this and the Rust gates below
  were run on the same product source `cf9d853c9` and remain valid.
- `cargo test --locked -p openscq30-lib -p openscq30-desktop` — exit 0; 14 test binaries, **1059 passed, 0
  failed, 2 ignored** (the two ignored lib doctests; per-suite lines in `.local/tray-446/final/cargo-test.log`).
- `cargo clippy --locked -p openscq30-lib -p openscq30-desktop --all-targets -- -D warnings` — exit 0.
- `cargo build --locked -p openscq30-desktop --bin openscl4` — exit 0 (binary hashes above).
- `python -B -m unittest discover -s scripts/tests` — **145 tests, OK** after adding 4 helper tests (the previous
  141 run plus 4 new `test_tray_panel_check.py` cases; the file now has 17 tests). Includes the updated
  `test_uia_delete_confirmation.py` (15 tests OK).
- `python -B scripts/model_parity_surfaces.py --check` — `model parity surface gate: green`.
- `git diff --check` — exit 0.
- PowerShell parser (`System.Management.Automation.Language.Parser::ParseFile`) on
  `scripts/tray-panel-check.ps1`, `scripts/tray-check-helpers.ps1`, `scripts/pilot-app-check.ps1`,
  `scripts/uia-postconditions.ps1` — 0 errors.
- Prettier 3.9.10 (`prettier --check desktop/ui/GUIDE.md docs/evidence/446-tray-panel-acceptance.md`) — OK.

### CI

- On `868fef3c6200eee62a14362f1cab5bfad2f468c0` (the previous report-only revision of PR #463): lint
  `49797913898` — success (<https://github.com/SckraT/OpenSCL4/actions/runs/49797913898>); test `49797913912` —
  success (<https://github.com/SckraT/OpenSCL4/actions/runs/49797913912>); test windows `49797913880` — success
  (<https://github.com/SckraT/OpenSCL4/actions/runs/49797913880>).
- On the preceding code+evidence revision `14f6a1ba0e0012109ac499b0bef86632d03292f8`: lint `49792249450`, test
  `49792249525`, test windows `49792249455` — all success.
- On the round-1 review-fix revision `1d77d5fe8c16ad6e2ef4a9de925f7eea48afff0c` (code
  `41ec7d6b49042a5ef12945cb35d0be614cc75dce` + regenerated evidence/report), all three `pull_request` workflows
  succeeded:
    - lint `49810075935` — success: <https://github.com/SckraT/OpenSCL4/actions/runs/49810075935>
    - test `49810076015` — success (Linux Rust tests under `dbus-run-session`):
      <https://github.com/SckraT/OpenSCL4/actions/runs/49810076015>
    - test windows `49810075946` — success:
      <https://github.com/SckraT/OpenSCL4/actions/runs/49810075946>

- On the round-1 report-only revision `786bde9bec05459cc9efd22cbd5b1c6b3b226995`: lint `49815551230` — success
  (<https://github.com/SckraT/OpenSCL4/actions/runs/49815551230>); test `49815551124` — success
  (<https://github.com/SckraT/OpenSCL4/actions/runs/49815551124>); test windows `49815551023` — success
  (<https://github.com/SckraT/OpenSCL4/actions/runs/49815551023>).
- After round-2 review, the tested scripts/tests revision is `49fe35486b33a9eddf11513ae1d20f82a991b77a`; this
  evidence and report commit on top changes only `docs/` (regenerated logs/screenshots and this report). The CI
  status for this final revision is recorded in the PR #463 checks/body; all previous revision runs above are
  green. The Linux CI job is the available check of the preserved Linux code paths, not a live Linux shell
  observation.

## Requirement map (#446)

| #446 requirement                                                                                                                                            | Where/how verified                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            | Result                                                                                                                                                       | Evidence kind                                                                                 |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------- |
| Extend `pilot-app-check.ps1` or add an isolated scenario per `desktop/ui/GUIDE.md`; real release demo path and modular `--desktop-pilot` with virtual A3954 | `scripts/tray-panel-check.ps1` added and documented in `desktop/ui/GUIDE.md`; six runs above                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  | PASS                                                                                                                                                         | Real Windows UIA + OS input; release demo / pilot virtual transport                           |
| Real left click on tray icon, panel appears; repeated click hides; Esc and outside click hide only the panel; child click does not close                    | All six runs: `Get-TrayIcon` (taskbar/overflow), real `Click`, panel windows/UIA, Win32 `mouse_event`; Escape/outside/titlebar click checks; child-tile click in the mode-capable runs (A3954, A3062; A3949 has no tiles)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | PASS                                                                                                                                                         | Real Windows shell/UIA; real mouse/keyboard input                                             |
| Right click gives native Windows menu; items present (device/status/battery, modes/presets when available); no LDAC in Windows menu; close menu             | All six runs: real right click, `#32768` popup of app pid, `MN_GETHMENU`/`GetMenuStringW` tree, screenshots `*-menu.png`, Escape close; negative LDAC check                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | PASS                                                                                                                                                         | Real Windows native menu via Win32 API (+UIA popup identity); UIA exposes popup as empty Pane |
| Tab and keyboard activation (Space/Enter), visible focus, accessible names/roles/states                                                                     | Tab walk over all enabled controls in every run, focus screenshots `*-panel-focus.png`; Space mode switch + real child-tile return + Enter preset only in the A3954 runs; Space mode switch + return in A3062; A3949 has only Open/Quit in the Tab walk; panel UIA trees with TogglePattern                                                                                                                                                                                                                                                                                                                                                                                                                                                   | PASS for available controls                                                                                                                                  | Real Windows UIA + real keyboard; focused states observed live                                |
| “Open OpenSCL4” button and menu item restore/show main window; second app launch restores it; explicit Quit terminates app normally                         | Panel Open and native menu Open checks in every run; second launch check in every run; explicit panel/menu Quit checks with `Test-TrayQuitOutcome` (running before quit, invoked, exited while waited, exit code 0; forced kill/non-exit/non-zero fail) in every run                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | PASS                                                                                                                                                         | Real Windows UI/mouse/keyboard + process exit outcome                                         |
| Logs confirm one session until exit and transport release after exit                                                                                        | Pilot runs: exact `opened,closed` (A3954) or alternating sequential pairs (A3062/A3949), final closed before exit. Release runs with existing `RUST_LOG=openscq30_lib::api::connection::session=debug`: exactly one `installed a new transport generation=1` line; legacy controller emits no opened/closed/release line, so transport release is not directly logged                                                                                                                                                                                                                                                                                                                                                                         | PASS (pilot); PARTIAL (release: one transport install logged, no release line)                                                                               | Pilot app log; release lib debug log; real process exit                                       |
| Battery, mode switch with return, preset applied while main window hidden; fresh main window agrees                                                         | A3954 EN/RU release/pilot: preset Enter while hidden restores Noise Canceling and marks preset; panel then switches to Normal and main Overview slider after Open reads 6, different from pre-hide 7 (release) / 11 (pilot). A3062 single battery, mode switch/return in panel; main-window fresh-state comparison is A3954 only; A3949 two batteries, no modes                                                                                                                                                                                                                                                                                                                                                                               | PASS for A3954 fresh-state; A3062 panel modes only                                                                                                           | Real UIA over states; virtual/demo transport; virtual controls are device confirmations       |
| No LDAC in panel/tray menu/settings while LDAC stays on supported device page; disabled sections apply without restart                                      | Panel and native menu have no LDAC in every run; Settings tray-item controls have no LDAC only in the four A3954 runs where that Settings phase runs (A3062/A3949 do not run the Settings tray-item phase; their composition settings were not checked). A3954 release/pilot and A3062 virtual: Overview quick toggle and Sound and effects page offer an enabled `Button name='LDAC'` with the localized note (A3954 release Off, A3954 pilot On, A3062 Off); `*-ldac-page.png` screenshot in all five runs. A3949 has no LDAC feature, so no positive LDAC page check is run for it (tray absence is checked). Disabled battery/modes/presets (A3954 runs only) saved off without restart and vanish from panel/menu while Open/Quit remain | PASS (positive LDAC page checks A3954/A3062; A3949 no LDAC feature; disabled sections A3954 only)                                                            | Real Windows UIA; native menu API; live Settings interaction                                  |
| A3062, A3954, A3949 virtual scenarios: one earbud / unsupported modes / no ANC on A3949 / EQ preservation A3062                                             | A3954/A3062/A3949 tray runs above: A3949 no modes/ANC and no LDAC feature, A3062 single battery/3 modes/no Airplane and positive Overview+Sound and effects LDAC controls, A3954 full modes and LDAC controls. Existing pilot 10d model phase drives A3062 Sound mode page and A3949 factory profiles. A3062 EQ preservation is covered by session tests (`live_eq_presets`, `a3062_equalizer_capture`, `a3027_family_replay` etc.), not re-measured in the tray UIA run. **One-earbud A3949 is NOT reproducible via the shipped virtual opener/UIA** (static two-earbud responder, no env/UI seam) and remains headless-only                                                                                                                 | PARTIAL: observed/closed for panel modes, battery, no-ANC, LDAC; **one-earbud A3949 not closed on virtual/UIA**; A3062 EQ preservation headless/session only | Real UIA for panel states; virtual transport; headless/session tests                          |
| EN/RU, light/dark themes                                                                                                                                    | Tray runs matrix above (release EN light, RU dark; pilot EN light, RU dark; model runs EN light / RU dark); UIA labels asserted in both languages, screenshots in both themes                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | PASS                                                                                                                                                         | Real Windows UIA + screenshots                                                                |
| 100/125/150/200 % scaling, long strings/navigation, work-area boundaries, multiple monitors                                                                 | Real host only 125 % Windows DPI (120 DPI) and app content scale 100 % in tray runs; long strings/navigation and 125 % content scale in headless/visual suite; 100/110/125 app scales in existing UIA regressions; 100/150/200 %, 200 % smaller display, negative second-monitor coordinates, anchor edge flips, clamping and reflow covered by W2 `tray_window::placement` tests and W3 component tests                                                                                                                                                                                                                                                                                                                                      | PASS for observed 125 %; other scales/multi-monitor headless-only (limitation)                                                                               | Real Windows at 125 %; headless/table geometry                                                |
| Linux: registration, close-to-tray, restore, quit, no-host contract #268 preserved; no compile-as-proof                                                     | No Linux shell runtime available locally (no WSL distro beyond dormant docker-desktop, Docker daemon pipe absent, no `dbus-daemon`/Xvfb). Verified by Linux CI `test` workflow (`dbus-run-session` full workspace tests) and untouched Linux code (`linux_tray.rs`, `tray_window` cfg); branch diff changes no product Rust/Linux behavior. Shell behavior itself not observed locally                                                                                                                                                                                                                                                                                                                                                        | CI only; shell behavior not observed locally                                                                                                                 | CI Linux tests; static cross-platform/headless only                                           |
| Evidence: reproducible commands, source SHA, binary hash, clean logs/screenshots, scripts tests; multi-platform/CI results                                  | This report, `docs/evidence/446-tray-*`, `docs/images/446-tray-*`, `scripts/tests/test_tray_panel_check.py` (17 tests; full scripts suite 145 tests), local gates and CI links; logs scrubbed, screenshots are exact app-window captures, panel screenshots verified tooltip-free                                                                                                                                                                                                                                                                                                                                                                                                                                                             | PASS                                                                                                                                                         | Evidence/report                                                                               |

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
   `the_laid_out_first_show_still_caps_to_the_confirmed_work_area_height`. On the final revision every first click
   reports `fits=True` with the full heights in the table above and the six regenerated runs pass 77/77, 77/77,
   78/78, 78/78, 60/60, 54/54. The failure is recorded in the script's own check name
   `the first left click opens the panel at the height its content needs` (which failed on the old SHA and passes
   on the fixed one).
2. **Stale pilot Settings assertion after W7 wiring (test maintenance in this branch).** `pilot-app-check.ps1`
   still asserted that the pilot with the icon on offers no tray-item choices (“it has no menu for”), reflecting
   the pre-W7 W4 state. With #445 the pilot native menu and tray-item settings are wired, so the check failed on the
   fixed revision. The scenario now scrolls the Settings page to the tray-item rows and positively asserts the
   battery, sound mode and quick preset checkboxes are present while LDAC remains absent; it refocuses the
   notification-area Toggle before turning the icon off. No assertion was removed or loosened. Python source test
   `test_uia_delete_confirmation.py` remains green.
3. **Previously reported local 9-FAIL breadcrumb geometry run** did not reproduce in the final pilot EN run.
4. **Round-1 review of PR #463 (all addressed in `41ec7d6b4` + regenerated evidence):**
    - Fresh main-window state was tautological (initial == final). A3954 runs now leave the panel in confirmed
      Normal (6) after applying the preset and verify main Overview reads 6, distinct from pre-hide 7/11; check
      logs `pre-hide initial=7/11; after Open=6`.
    - LDAC page was falsely claimed in regression logs. Added positive UIA checks in all four A3954 tray runs on
      Overview quick toggle and Sound and effects page (`Button name='LDAC'`, enabled, toggle state, localized note)
      with `*-ldac-page.png` screenshots; report/PR now state regression logs only cover quick-toggle LDAC (pilot)
      and not the page.
    - Dirty `panel-open` screenshots: root cause was the shell `Xaml_WindowedPopupClass` `PopupHost` tooltip appearing
      ~1 s after hover; `Park-PanelCursor` now polls/waits until no shell popup overlaps the panel, and each run
      asserts zero overlap. All six `panel-open` images regenerated and visually checked (Open and Quit visible, no
      tooltip).
    - Empty preset group was tautological: `Test-TrayPanelTree` now requires no Quick presets group and no stray
      preset button when `PresetNames` is empty; A3062/A3949 `Presets` checks regenerated; unit tests cover clean
      absence and extra group/button rejection.
    - Report summary scoped per model: Space/child-tile/Enter/preset/LDAC-page/disabled sections only in the relevant
      A3954 (or A3062 mode-only) runs; A3949 common checks only. Screenshot counts corrected below.
    - Identifier checks renamed honestly to “no MAC-like address or drive path” / “no MAC-like device address” with
      positive/negative unit tests; no claim about serials or source names remains.
    - Dead `SliderInitial` profile field removed; only runtime `$script:initialSlider` and actual observed values are
      used.
    - GUIDE documents `-Device A3062|A3949` as `-Mode pilot` only, `-ContentScale 100|110|125`, and that 125 % is
      the reference host's display property.
    - Script example paths use `<build>/debug/openscl4.exe`; machine paths removed from changed source files.
    - Quit check no longer depends on a flag set only in cleanup: `Test-TrayQuitOutcome` requires alive-before,
      invoked, exited while awaited and exit code 0; unit tests reject non-exit, forced kill, non-zero and dead-before
      cases.
    - Optional probes: one-earbud A3949 is not reachable through the existing virtual opener/fixtures; recorded as
      not closed end-to-end (headless-only). Release lifecycle logging was probed with existing `RUST_LOG`; the lib
      session debug line records one installed transport, but the legacy controller emits no close/release line;
      reported honestly with the command/filter and partial evidence.
5. **Round-2 review of PR #463 (addressed in `49fe35486` + regenerated evidence):**
    - The PR body had not been updated after round 1. It is now rewritten from the actual final artifacts (new
      SHAs, counts, per-model scope, limitations and CI); `gh pr view 463 --json body,headRefOid,isDraft` is checked
      for the new SHA/numbers after the edit. This report no longer implies an update that did not happen.
    - The dead `$script:forcedTermination` initialization/assignment was removed completely; the cleanup log line
      `FORCED TERMINATION ... during cleanup (not an explicit Quit)` remains informational only and the source test
      asserts the identifier is absent. All six tray runs were regenerated with the final script.
    - A3062's LDAC support was corrected: A3062 is not LDAC-less. The shared `Assert-MainLdacControls` helper now
      runs for A3954 and, after navigating the restored A3062 main window to Overview, for A3062 as well: Overview
      quick toggle and Sound and effects page both show an enabled `Button name='LDAC'` (`toggle=Off`) plus the
      localized note on A3062, and `446-tray-pilot-a3062-en-light-ldac-page.png` is saved. The A3062 run now has 60
      checks; positive LDAC page evidence covers five runs (four A3954 + one A3062). Only A3949 has no LDAC feature
      and gets no positive LDAC page check. The tray panel and native menu show no LDAC in every run; the Settings
      tray-item controls show no LDAC only in the four A3954 runs where that Settings phase runs (not checked for
      A3062 or A3949).
    - The tray-settings save loop now waits up to 8 s per item and retries once if a checkbox is still on or the
      config line has not appeared, logging the config if it still fails; this hardening was added after observing
      one transient `presets saved off=False` that a plain rerun passed. All six final runs pass.
    - Optional probes repeated: one-earbud A3949 still requires a product-side debug seam and is left explicitly
      PARTIAL/headless-only rather than modifying product behavior; release lifecycle still has only the single
      installed-transport debug line and no close/release line, so it remains PARTIAL as stated.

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
- **One-earbud A3949 on virtual/UIA.** Not reproducible without a product change: the existing virtual opener
  serves the static captured two-earbud `VirtualA3949` state and has no env/UI control for one earbud. The #446
  one-earbud part is therefore covered only by headless Rust/component tests and is not claimed fully closed.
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
- **A3062 EQ preservation** is covered by the session/headless suites and the existing pilot model-page UIA
  (`Sound mode` tiles, factory presets) rather than a fresh Equalizer read-back in the tray scenario.
- **Native menu accessibility representation.** On this Windows build the `#32768` native popup is exposed to UIA
  as a Pane with zero descendants; the scenario confirms its ownership/foreground window through UIA and reads the
  actual menu items with the documented Win32 menu API, clicks top-level Open/Quit with real mouse coordinates and
  screenshots the popup. Submenu items (`Sound mode`, `Quick presets` modes/presets) are read from the real HMENU
  and their panel actions are exercised live; submenu items themselves were not clicked via the native menu (covered
  by W7 headless menu routing tests).
- **Release lifecycle logs.** With `RUST_LOG=openscq30_lib::api::connection::session=debug` the release path logs
  exactly one `installed a new transport generation=1` line; the legacy controller emits no session opened/closed
  or transport-release lines, so “one session and transport released after exit by logs” remains fully proven only
  for the modular pilot runs. Release evidence is the single installed transport line, uninterrupted connected UI
  state and its own natural exit code 0.

## Evidence files

- Tray logs (checks and scrubbed UIA/observation logs):
  `docs/evidence/446-tray-release-en-light-{checks,uia}.txt`,
  `docs/evidence/446-tray-release-ru-dark-{checks,uia}.txt`,
  `docs/evidence/446-tray-pilot-en-light-{checks,uia}.txt`,
  `docs/evidence/446-tray-pilot-ru-dark-{checks,uia}.txt`,
  `docs/evidence/446-tray-pilot-a3062-en-light-{checks,uia}.txt`,
  `docs/evidence/446-tray-pilot-a3949-ru-dark-{checks,uia}.txt`.
- Tray screenshots (`docs/images/446-tray-*.png`): 62 PNGs generated by this scenario across the six runs
  (A3954 release/pilot: 12 each — `panel-open`, `panel-focus`, `panel-mode-switched`, `panel-preset-applied`,
  `panel-reopened`, `panel-sections-disabled`, `menu`, `menu-sections-disabled`, `main-after-open`,
  `main-after-menu-open`, `preset-created`, `ldac-page`; A3062: 8 — `panel-open`, `panel-focus`,
  `panel-mode-switched`, `panel-reopened`, `menu`, `main-after-open`, `main-after-menu-open`, `ldac-page`; A3949:
  6), plus two files named `446-tray-restored-{en,ru}.png` produced by the existing `pilot-app-check.ps1` tray
  phase inside the unchanged regressions — 64 files matching `446-tray-*.png` in total. Names follow the logs'
  `saved ...` lines. All six `panel-open` captures are tooltip-free (checked by UIA/overlap assertion and visually).
- Existing UIA regression evidence: `docs/evidence/446-app-check-{en,ru}-{checks,uia}.txt` (pilot) and
  `docs/evidence/446-release-app-check-{en,ru}-{checks,uia}.txt` (release) with the corresponding
  `docs/images/446-*.png` screenshots; 331 PNGs total for tray and regression runs (about 41 MB).
- Pre-fix defect reproduction log (scrubbed, old revision `0d622256c`):
  `docs/evidence/446-pre-fix-first-show-0d622256c.txt` (release EN light) and the matching pilot run detail in
  this report; kept separately from the final evidence set.
