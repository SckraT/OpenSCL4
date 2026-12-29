# #446 W8 — Windows tray panel acceptance, live transitions and Linux preservation

Historical screenshot paths and filename patterns refer to the [UIA archive](screenshots.md).

End-to-end acceptance of the Windows tray panel (#439–#445) on the integrated W7 revision, including the W7 debug
seams for a one-earbud A3949, a live target switch between saved virtual records, deterministic link loss and
recovery on a live pilot session, the legacy release lifecycle log, and the polished panel UI with its optional
Airplane Mode tray setting. It also records what could not be observed on this machine (Linux shell runtime, other
display scales/monitors, physical Bluetooth, packaging and remaining transient protocol states). W8 changes only
acceptance scripts, their tests, GUIDE wording and evidence; the product Rust code is the tested W7 base revision and
is not modified by this branch.

## Review fixes and Windows rerun on b5b2b000e (2026-12-20)

This rerun supersedes the earlier W7 results below for the eight tray scenarios. The earlier evidence and screenshots
remain tied to their original builds.

- W7 product commit `b5b2b000e0ab86d2a3d4da2075709cd9c223f68c` was merged into W8 at `246fad256df0c1528d6b3e93bcd742775ad4f415`.
  The acceptance script revision is `1162d6821b67decb759875ee5ac9c00a92d590d0`. W8 has the same product sources and dependencies as W7.
- The Windows debug executable came from the W7 worktree with an isolated target, `CARGO_PROFILE_DEV_DEBUG=0`,
  `CARGO_INCREMENTAL=0` and `cargo test --locked -p openscq30-desktop --no-fail-fast`. It has 110,766,592 bytes
  and SHA-256 `3D2A43F551FA3671B63A8BFD4540F50957C870E444F427D1B770EB403A46CC55`.
- The modular path now rejects a duplicate preset after trimming its name, invalidates a replaced record's old
  actions and clears the last-applied mark on a new connection. Retry preserves the submitted strength. Hiding
  Modes removes the tray retry while leaving the main banner usable. A confirmed preset updates the mode and
  saved cards together before Retry, including when a later setting result arrived first.
- The Desktop suite passed 682 library and 55 integration tests, including the translation checks.
  Formatting, strict Desktop Clippy and all 146 Python tests passed.
- The icon was in the Windows overflow flyout. Earlier exploratory runs on an intermediate binary missed the first
  click there. The harness now lets the pointer settle for 600 ms and checks the same icon and rectangle again
  before clicking once. This change only affects the overflow branch of the automation. No production timer changed.
- Results below cover one Windows desktop at 125% with virtual devices and app content scale 100%.
  They do not establish physical Bluetooth, Linux shell, multi-monitor or other system DPI behavior.

### Windows tray checks

The eight completed runs passed 574 checks. Each used a fresh app configuration and ended with explicit Quit.
The first A3949 RU run lost foreground during menu restoration while the console test also ran OpenSCL4.
The harness stopped that run and detected a second process. That attempt is excluded. The isolated rerun passed.
[English panel](https://github.com/SckraT/OpenSCL4/blob/c21232befddb64b595785837c6a867d760cdddca/docs/evidence/446-b5b2b000/446-tray-pilot-en-light-panel-preset-applied.png) ·
[Russian panel](https://github.com/SckraT/OpenSCL4/blob/c21232befddb64b595785837c6a867d760cdddca/docs/evidence/446-b5b2b000/446-tray-pilot-ru-dark-panel-preset-applied.png) ·
[Space One Pro](https://github.com/SckraT/OpenSCL4/blob/c21232befddb64b595785837c6a867d760cdddca/docs/evidence/446-b5b2b000/446-tray-pilot-a3062-en-light-panel-open.png) ·
[P20i pair](https://github.com/SckraT/OpenSCL4/blob/c21232befddb64b595785837c6a867d760cdddca/docs/evidence/446-b5b2b000/446-tray-pilot-a3949-ru-dark-panel-open.png) ·
[P20i single](https://github.com/SckraT/OpenSCL4/blob/c21232befddb64b595785837c6a867d760cdddca/docs/evidence/446-b5b2b000/446-tray-pilot-a3949-one-earbud-en-light-panel-open.png)

| Run                               | Passed | Evidence                                                                                                                                          |
| --------------------------------- | -----: | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| pilot-en-A3062-virtual            |     64 | [checks](446-b5b2b000/446-tray-pilot-a3062-en-light-checks.txt) · [UIA](446-b5b2b000/446-tray-pilot-a3062-en-light-uia.txt)                       |
| pilot-en-A3949-virtual-one-earbud |     61 | [checks](446-b5b2b000/446-tray-pilot-a3949-one-earbud-en-light-checks.txt) · [UIA](446-b5b2b000/446-tray-pilot-a3949-one-earbud-en-light-uia.txt) |
| pilot-en-A3954-virtual            |     90 | [checks](446-b5b2b000/446-tray-pilot-en-light-checks.txt) · [UIA](446-b5b2b000/446-tray-pilot-en-light-uia.txt)                                   |
| pilot-en-A3954-virtual-fault      |     27 | [checks](446-b5b2b000/446-tray-pilot-fault-en-light-checks.txt) · [UIA](446-b5b2b000/446-tray-pilot-fault-en-light-uia.txt)                       |
| pilot-ru-A3949-virtual            |     58 | [checks](446-b5b2b000/446-tray-pilot-a3949-ru-dark-checks.txt) · [UIA](446-b5b2b000/446-tray-pilot-a3949-ru-dark-uia.txt)                         |
| pilot-ru-A3954-virtual            |     90 | [checks](446-b5b2b000/446-tray-pilot-ru-dark-checks.txt) · [UIA](446-b5b2b000/446-tray-pilot-ru-dark-uia.txt)                                     |
| release-en-A3954-virtual          |     92 | [checks](446-b5b2b000/446-tray-release-en-light-checks.txt) · [UIA](446-b5b2b000/446-tray-release-en-light-uia.txt)                               |
| release-ru-A3954-virtual          |     92 | [checks](446-b5b2b000/446-tray-release-ru-dark-checks.txt) · [UIA](446-b5b2b000/446-tray-release-ru-dark-uia.txt)                                 |

To reproduce, use `pwsh -NoProfile -File scripts/tray-panel-check.ps1 -ExePath <build>/debug/openscl4.exe`
with `-Mode`, `-Language`, `-Device` and `-PilotOpener` as listed in each run name. Use `-Theme light` for English
and `-Theme dark` for Russian. Release runs use the default demo opener. Pass `-EndWith panel` for A3062 and
A3949, and `-Scenario fault` for the virtual-fault opener. Keep the desktop available to the test for real input.

## Revisions and build

- Base branch and PR: `codex/tray-445-wiring` (draft PR #456). The final base is
  `a9957aa10182af7b1355bd8a6d7f21255af37585`, on top of the previous accepted W7
  `c7870faab47b5125f2d61ddf909c1b68ec4b9e28` and the post-review W7 work:
  `5c301754b`/`114de1175`/`b0ce5daa5`/`89846dead`/`afa7451d2` (S1 typed command identity, banner ordering and
  held-reply tests), `e61ebe0cf` (F4 per-record quick-preset revision), `d27668b95`/`acf2c9773`/`225f928fa`
  (F5 truthful/hedged notices in all 15 `.po`), `f13f8417c` (docs), `ed812fa99` (T1 main-window mode Retry
  independent of the tray notice owner), `71a322bf5` (direct retry guard and deferred retry at a pending preset),
  `af494c47d` (partial preset confirmed state, bounded watermarks, newer main-choice displacement) and
  `256790156` (immediate tray-host redraw after displacement). These closed the post-review S1/F4/F5 and T1 P2
  work. A second independent review of all eight tray PRs (Minimax, 2026-12-19) then found five P2, all fixed in:
  `fce89fc09` (library Retry busy guard, per-revision snapshot watermark in the shared view event handler,
  `RejectedBeforeWrite` preserved through submit, tray preset availability following library readiness, and the
  modular pilot's new optional tray menu sections/composition switches gated to Windows so Linux keeps its previous
  hidden behaviour), `280441943` (sleep-audio admission waits and real path tests), `e353133de` (held-reply
  synchronization for the busy-profile test), `fdb095b7b` (immediate tray redraw when library busy starts) and
  `a9957aa10` (test-only: wait for the preset frame before the deferred-retry assertion; fixed the first Linux CI
  run's timing failure on `fdb095b7b`). W7 PR #456 final CI on `a9957aa1` is 4/4 green: lint 50432788000, test
  50432788005, test android 50432787955, test windows 50432788333. The first CI run on `fdb095b7b` failed only that
  test timing assertion and the test-only `a9957aa10` fixed it; product code is unchanged since `fdb095b7b`.
- Acceptance branch: `codex/tray-446-acceptance`. It carries the earlier W8 acceptance, the review fixes (`P4`/`P5`),
  the W7-seam acceptance, polish/Airplane Mode acceptance and earlier W7 merges (`0aa0e07c4` as `3ae7e9d3a`,
  `ee39cd99a` as `6f0f32d13`, `d7c5fd329` as `16a04592a`, `927a03d07` as `bf48f6c93`, `c7870faab` as
  `d1b81c8ab`). Final W7 `fdb095b7b` was merged cleanly as `0ff3a9de60b3c57d19b2daf8a06a159a112bb890`, then the
  test-only `a9957aa10` as `d0b48a3ed5e07b260a158a38abea4f7853579148` (both no conflicts). The final code/tree
  revision is `d0b48a3ed`; the evidence/report commit is on top and changes only `docs/` (W8 does not change product
  Rust code; final HEAD and CI will be recorded in PR #463 after the push).
- Build of the final exe (from the W8 worktree at `d0b48a3ed`): `CARGO_TARGET_DIR` set to an isolated target
  directory outside the worktree, `CARGO_BUILD_JOBS=1`, `CARGO_INCREMENTAL=0`,
  `cargo build --locked -p openscq30-desktop --bin openscl4` — exit 0, 3m 40s (`Finished dev profile ... in
3m 40s`; exe timestamp 2026-12-19 06:38:26 local).
- Final binary (`d0b48a3ed` tree): `openscl4.exe`, **122,105,856 bytes**, SHA-256
  `E83A35D55C113FDF78784159579EC9D123959C6E4711ED328B186D00F3D94D60` (debug build, 2026-12-19 06:38:26 local,
  2.14.0 windows x86_64; rebuilt from the final merged tree at `d0b48a3ed`; this exact binary was used for all runs below). All eight tray/transition runs
  and all four UIA regressions below were repeated on this final exe.
- Device seams (all documented W7 debug-only seams; a release build ignores them): `OPENSCQ30_DEMO=A3954` for the
  legacy demo path; `OPENSCL4_PILOT_TEST_OPENER=virtual` seeds saved A3954/A3062/A3949 records and answers each with
  its own virtual responder; `virtual-one-earbud` answers A3949 as `VirtualA3949OneEarbud` (TWS-connected false, left
  battery present, right battery absent); `virtual-fault` answers A3954 through
  `ControllableVirtualSoundcoreDevice` and watches `OPENSCL4_PILOT_TEST_FAULT_DIR` for the consumed `drop`/`recover`
  files (default temp `openscl4-pilot-fault`). No hardware, socket, real adapter or system display/device setting
  was changed.
- Host: Windows 11 Pro 10.0.26300, interactive desktop, one 2560×1440 display at 125 % (120 DPI), taskbar 60 px,
  work area 2560×1380. Application content scale 100 % for all tray runs. No physical Bluetooth device was used.
- **Linux behaviour preservation.** The second-review fix keeps the modular pilot's previous Linux behaviour: the
  new W7 optional tray menu sections and composition switches are wired only for Windows; on Linux the pilot keeps
  its pre-W7 hidden optional sections/switches and leaves saved `trayItems` untouched, while the release window's
  Linux path was not extended by this fix. No local Linux shell runtime was available; Linux CI (`test`,
  `dbus-run-session`) is the only Linux execution and is not presented as a live Linux desktop observation.
- The sections below keep the earlier W8 acceptance history (previous `c7870faab`/`256790156` builds and UIA sets).
  The final acceptance on `d0b48a3ed` / W7 `a9957aa1` is the section "Final acceptance on W7 a9957aa1" and
  supersedes earlier statements about what was or was not rerun.

## What was added / changed

- `scripts/tray-panel-check.ps1`:
    - W7 polish/airplane-mode additions: the A3954 runs check the Settings `Airplane Mode`/`Режим полёта` CheckRow
      default On, save `airplaneMode = false`, then verify the panel and native menu; for release A3954 the default
      four-mode panel/menu (including the optional Airplane Mode tile/entry) loses only Airplane Mode and keeps
      Noise Canceling, Transparency, Normal, the confirmed selected Normal mode, battery tiles and the preset, then
      saving `airplaneMode = true` restores the release tile and four modes. Pilot A3954 starts with its three
      confirmed modes (Normal/Noise Canceling/Transparency); its optional setting saves Off/On and the panel/menu
      keep exactly those three modes. The checks record `settings-tray-choices`, `panel-airplane-hidden`,
      `menu-airplane-hidden`, `panel-airplane-restored` and `menu-airplane-restored` PNGs. Battery tiles are checked
      through their unchanged full accessible labels (`Left: 0 %`, `Right: 0 %`, `Case: 10 %`, `Left: 96 %`,
      `Right: 98 %`, `Case: 100 %`, `Battery: 30 %`, `Right: Unknown`).
    - One-earbud variant: `-PilotOpener virtual-one-earbud` (only `-Mode pilot -Device A3949`). The main window is
      navigated to Overview and checked for the `1 earbud` badge, `Left: 100%`, `Right: —`, the
      unavailable-equalizer/LDAC note and `Available when both earbuds are connected`, with no Sound mode tab, mode
      buttons or LDAC control. The panel uses `Left: 100 %` / `Right: Unknown`, keeps the A3949 no-mode/no-preset shape
      and remains usable for Open/Quit.
    - Target-switch checks on every pilot switch from the initially connected A3954 record to a saved A3062/A3949
      record (including the one-earbud A3949 run): reads the live pilot log after startup (`opened`) and after the card
      switch (`opened,closed,opened`), and checks the reopened panel and native menu show only the new target with no
      previous `Liberty 4 Pro` name, no old A3954 case battery, and (through the existing panel/menu helpers) no old
      modes or presets. The final natural Quit must yield `opened,closed,opened,closed`.
    - Release lifecycle: release runs set the existing `RUST_LOG` selector to
      `openscq30_desktop::lifecycle=debug,openscq30_lib::api::connection::session=debug` and assert the log contains
      exactly one `installed a new transport generation=1` and exactly the lifecycle sequence
      `opened,released,closed` (one `release session opened`, one `release transport released`, one
      `release session closed`) after the explicit panel Quit and natural exit.
    - Focused fault scenario `-Scenario fault -PilotOpener virtual-fault` (English UI): launches the real pilot with
      the fault directory, navigates to Overview, reads the initial confirmed slider (11), opens the tray panel while
      Ready, writes `drop`, waits for the app's `pilot_fault` log and the live UIA transitions
      (`Reconnecting…` in the panel, `Not connected` / `Reconnecting to Liberty 4 Pro` in the main window, all three
      mode tiles visible but disabled, Noise Canceling still the last confirmed selection, Open/Quit still enabled).
      It clicks the disabled Normal tile with real Win32 input, waits and checks the panel stays Reconnecting, the
      selection is unchanged, no pending/confirmation text appears, and no second session event is logged while no
      `recover` file exists. Writing `recover` then waits for the same panel to show `Connected`, modes enabled, Noise
      Canceling preserved and Normal unselected; the main window returns to Connected, the slider still reads 11
      (refused command not replayed), and the pilot log still has only its one `opened` event. A subsequent deliberate
      real click on Normal is confirmed in the same session and moves the Overview slider to 6. The scenario ends with
      the panel Quit and natural exit code 0; final log checks require exactly one opened session and one closed
      session (`opened,closed`), one `pilot fault scenario requested a link drop disconnected=true` and one
      `pilot fault scenario allows reconnect`, and no MAC-like address. No Kill is used for the Quit evidence.
    - Evidence names: `446-tray-<mode>[-<device>][-one-earbud|-fault]-<language>-<theme>-{checks,uia}.txt` and
      matching PNG prefix; all interactive runs are sequential, harness-owned stray processes are never used as a
      Quit result.
- `scripts/tray-check-helpers.ps1`: added `Get-ReleaseLifecycleEvents` (parses the release `opened`, `released`,
  `closed` lines) beside the pure geometry, menu, panel-tree, natural-Quit, pilot-log and scrub helpers.
- `scripts/tests/test_tray_panel_check.py`: **18 tests**; source assertions include the new Airplane Mode
  default/save-off/restore checks and screenshot names. `scripts/tests/test_uia_delete_confirmation.py` asserts the
  new `Airplane Mode`/`Режим полёта` CheckRow in `pilot-app-check.ps1` (release full-page scan, keyboard Tab/Space,
  pilot scrolled tray rows, `airplaneMode = false/true`). Full scripts suite: **146 tests OK**.
- `scripts/pilot-app-check.ps1`: updated for W7's Settings CheckRow between Sound mode and Quick presets; the
  release Settings chain now tabs through modes and Airplane Mode, verifies its default On through the
  `airplaneMode = false`/`true` saves and TogglePattern states, and continues to Quick presets; the pilot Settings
  tree requires the Airplane Mode choice alongside battery/modes/quick presets. All four UIA regressions (pilot
  EN/RU, release EN/RU) were rerun on the `ee39cd99a` merge exe — see below.
- `desktop/ui/GUIDE.md`: documents the new `-PilotOpener` and `-Scenario fault` options, the one-earbud and fault
  debug env protocols and their log targets, the release lifecycle `RUST_LOG` filter, target-switch checks, the new
  Airplane Mode tray checks and battery-tile labels, and the variant evidence names.
- Product Rust code and W7's seams were not changed by W8.

## Commands and results

> The matrices below record the historical `c7870faab` iteration (binary `DBC601AE…`). The same command scopes were rerun on the final `E83A35…` binary; final counts and the four final UIA reruns are in "Final acceptance on W7 a9957aa1".

All listed runs used `-ExePath <isolated target>/debug/openscl4.exe` (the final DBC601AE… binary above),
`-EvidenceSet 446` and the corresponding output directory `.local/tray-446/r12/final/<name>`. All exited 0 with
**0 FAIL**.

| Run name (`-OutDir .local/tray-446/r12/final/<name>`) | Command scope                                                                                        | Result               |
| ----------------------------------------------------- | ---------------------------------------------------------------------------------------------------- | -------------------- |
| `release-en-light`                                    | `-Mode release -Language en -Theme light`                                                            | **92 PASS / 0 FAIL** |
| `release-ru-dark`                                     | `-Mode release -Language ru -Theme dark`                                                             | **92 PASS / 0 FAIL** |
| `pilot-en-light`                                      | `-Mode pilot -Language en -Theme light`                                                              | **90 PASS / 0 FAIL** |
| `pilot-ru-dark`                                       | `-Mode pilot -Language ru -Theme dark`                                                               | **90 PASS / 0 FAIL** |
| `pilot-a3062-en-light`                                | `-Mode pilot -Device A3062 -Language en -Theme light -EndWith panel`                                 | **64 PASS / 0 FAIL** |
| `pilot-a3949-ru-dark`                                 | `-Mode pilot -Device A3949 -Language ru -Theme dark -EndWith panel`                                  | **58 PASS / 0 FAIL** |
| `pilot-a3949-one-earbud-en-light`                     | `-Mode pilot -Device A3949 -PilotOpener virtual-one-earbud -Language en -Theme light -EndWith panel` | **61 PASS / 0 FAIL** |
| `pilot-fault-en-light`                                | `-Mode pilot -Scenario fault -PilotOpener virtual-fault -Language en -Theme light`                   | **27 PASS / 0 FAIL** |

Total for the eight runs: **574 PASS / 0 FAIL**. The A3954 runs grew from 78/79 to 92/90 checks with the explicit
Airplane Mode default/hidden/restored checks; the other four scenarios keep their previous check counts and all pass
on the new panel visuals.

Observed panel sizes on first real click on the final `c7870faab` exe after the compact `TrayBatteryTile` height fix,
the battery-card layout fix and the W7 polish (battery tiles, control radius, outline and footer padding):

| Model / path           | First-click panel physical size      | Logical size | Batteries                            | Sound modes                                                                              | Presets  |
| ---------------------- | ------------------------------------ | ------------ | ------------------------------------ | ---------------------------------------------------------------------------------------- | -------- |
| release A3954          | 470×689 at (1759,676)-(2229,1365)    | 376×551      | Left 0 %, Right 0 %, Case 10 %       | Noise Canceling (selected), Transparency, Normal, Airplane Mode                          | Tray 446 |
| pilot A3954            | 470×604 at (1759,761)-(2229,1365)    | 376×483      | Left 96 %, Right 98 %, Case 100 %    | Normal, Noise Canceling (selected), Transparency                                         | Tray 446 |
| pilot A3062            | 470×508 at (1759,857)-(2229,1365)    | 376×406      | Battery 30 % (single device battery) | Noise Canceling, Transparency, Normal (Normal selected)                                  | none     |
| pilot A3949 two-earbud | 470×373 at (1759,992)-(2229,1365)    | 376×298      | Left 100 %, Right 80 %               | no Sound mode section / no ANC entry                                                     | none     |
| pilot A3949 one-earbud | 470×373 at (1759,992)-(2229,1365)    | 376×298      | Left 100 %, Right Unknown            | no Sound mode section / no ANC entry                                                     | none     |
| pilot A3954 fault      | 470×508 physical (fault screenshots) | 376×406      | Left 96 %, Right 98 %, Case 100 %    | Normal, Noise Canceling (selected), Transparency (no preset created in this focused run) | none     |

The `TrayBatteryTile` text bounds on the final `c7870faab` exe are 85 physical px high (68 logical) for the three-tile rows (release/pilot A3954; before `927a03d07` they were 177 physical px = 141.6 logical). The device card's UIA group is now 225 physical px = 180 logical high (was 307 at `927a03d07` and 317 at `d7c5fd329`), leaving 15 physical px below the tile row instead of ~97. Measured panel heights are 470×689 / 470×604 / 470×508 / 470×373 / 470×508 (release / pilot / A3062 / A3949 two-earbud and one-earbud / fault) — see the table; compared with `927a03d07` the three-battery A3954 release/pilot and fault rows shrink by 82 physical px and A3062/A3949 return by 5 px to their `d7c5fd329` heights. `fits=True` and all height checks still pass; the scripts have no hard-coded panel-height expectation (they check the 376 logical px width and content fit).

### Common tray contract still verified

All six original tray runs (four A3954 plus A3062 two-earbud/no-preset and A3949 two-earbud) plus the one-earbud run
verify: real Win32 left click/right click, foreground panel, `WS_EX_TOOLWINDOW` set and `WS_EX_APPWINDOW` clear
(exstyle 0x190), inside the work area above the taskbar, expected logical width at the host's 125 % display DPI,
UIA root/device/battery/modes, unsupported modes absent and no mode section for A3949, strict empty preset groups,
no LDAC in the panel, no MAC-like address or drive path, Escape/outside click/repeated-click behavior, Tab walk, Open
button and native menu Open, second launch, natural Quit with exit code 0, and no shell tooltip overlap in the
panel screenshots (`shell tooltip popups ...: 0`; all panel-open PNGs inspected — Open and Quit visible). The new
`TrayBatteryTile`s keep role `text` with the full `<caption>: <value>` accessible label (for example `Left: 0 %`,
`Right: 98 %`, `Case: 100 %`, `Battery: 30 %`, `Right: Unknown`), so every existing tree check still passed without
weakening; the polished 12 px control radius, 1 px `Theme.line` outline, 16 px footer padding and outline-aware
screenshots are visible in the regenerated PNGs.

### W7 visual polish, optional Airplane Mode tray setting and pending/notice fixes (`38d626fd9`, `0aa0e07c4`, `ee39cd99a`, `927a03d07`, `c7870faab`)

All four A3954 runs (release/pilot × EN light/RU dark) were rerun on the final exe after the W7 polish, the new
setting, the `0aa0e07c4` hidden-pending settlement fix, the `ee39cd99a` S1/F5/F4 fixes, the `927a03d07` compact
battery-tile height fix and the `c7870faab` battery-card layout fix. `settings-tray-choices.png`
records the release/pilot Settings page with the new `Airplane Mode` (EN) /
`Режим полёта` (RU) CheckRow checked by default; the Settings phase also checks LDAC is absent and the Battery,
Sound mode and Quick presets rows exist. Then each A3954 run:

- saves `airplaneMode = false` through the real CheckRow TogglePattern and confirms both the control's Off state and
  the config line `airplaneMode = false` (no restart);
- reopens the real tray panel and native `#32768` menu. In **release A3954** the default first panel/menu had the
  optional 4th `Airplane Mode` tile/entry checked explicitly (`the default A3954 release panel shows the optional
Airplane Mode tile`, `... native menu offers the optional Airplane Mode entry`); with the setting Off the panel
  and menu now have exactly Noise Canceling, Transparency and Normal, keep selected Normal (`toggle=On`, matching the
  confirmed Overview slider 6), keep Noise Canceling/Transparency Off, keep the battery tiles, Open/Quit, Tray 446
  preset and Sound mode submenu, and contain no `Airplane Mode`. The hidden-airplane release panel is `470×604` at
  `(1759,761)-(2229,1365)` (it shrinks by one tile row from `470×689`); `panel-airplane-hidden.png`,
  `menu-airplane-hidden.png`;
- **pilot A3954** has its confirmed three modes (Normal, Noise Canceling, Transparency) by design of the pilot
  responder/scale (it offers no Airplane Mode tile before or after); the option still saves `airplaneMode = false`
  live, and the panel/menu keep exactly the same three modes, selected Normal and preset. This is recorded as the
  pilot path of the shared setting, not as an Airplane tile in the pilot;
- enables the CheckRow again, confirms the On state and `airplaneMode = true` saved, reopens panel and menu. In
  release A3954 the `Airplane Mode` tile/entry is back alongside Noise Canceling, Transparency and Normal
  (`panel-airplane-restored.png`, `menu-airplane-restored.png`; panel `470×689` at `(1759,676)-(2229,1365)`), still
  with confirmed Normal selected; pilot A3954 again keeps its three modes exactly as offered. The existing
  disabled-section phase then turns Battery/Sound mode/Quick presets off and checks the sections vanish; no tree
  check was loosened, and all 92/92 release and 90/90 pilot checks passed in EN and RU.

### Positive LDAC and fresh-main evidence (A3954, A3062)

- **A3954** release EN/RU and pilot EN/RU: after applying the hidden-window preset (Noise Canceling restored) the
  panel is deliberately left on **Normal**; Open restores the main window and Overview reads slider **6**, distinct
  from the pre-hide **7** (release) / **11** (pilot). The pre-hide check also asserts the initial Noise Canceling
  position differs from Normal=6.
- **LDAC on supported device pages**: all four A3954 runs verify an enabled `Button name='LDAC'` on Overview
  (release Off, pilot On) and, after opening **Sound and effects**, the localized LDAC note plus `Text name='LDAC'`
  and an enabled `Button name='LDAC'` toggle (release Off, pilot On), with `*-ldac-page.png`. A3062 (EN light) is
  checked too: after Open it navigates to Overview and verifies the enabled LDAC quick toggle (`toggle=Off`), then
  Sound and effects with the localized note and enabled LDAC toggle (`toggle=Off`), and saves
  `446-tray-pilot-a3062-en-light-ldac-page.png`. **A3949 has no LDAC feature**, so no positive LDAC page check is run
  for it; its panel and native menu must carry no LDAC entry.
- **Settings tray-item phase** runs only in the four A3954 runs: Battery/Sound mode/Airplane Mode/Quick presets
  checkboxes are present there (Airplane Mode default On; see the dedicated section above), LDAC is absent; saving
  the three section switches off without restart makes those sections vanish from the panel and native menu while
  Open/Quit remain. A3062/A3949 do not run this Settings composition phase; only their panel and native menu are
  checked for no LDAC.

### One-earbud A3949 (W7 `virtual-one-earbud` seam)

`pilot-a3949-one-earbud-en-light` (61 PASS / 0 FAIL) starts the pilot with `OPENSCL4_PILOT_TEST_OPENER=virtual-one-earbud`,
connects the saved A3949 record through its My devices card after the initial A3954 session, then opens main
Overview and the tray panel. Real UIA evidence:

- The startup log contains one `pilot session opened` for A3954; the target switch closes it and opens the A3949
  session (`opened,closed,opened`); final Quit gives `opened,closed,opened,closed`. The panel/menu after the switch
  name only the new target, without `Liberty 4 Pro` or the old A3954 case battery.
- Main Overview shows `Text name='1 earbud'`, `Text name='Left: 100%'`, `Text name='Right: —'`, the localized note
  `Only one earbud is connected. The equalizer is unavailable, LDAC cannot be switched, and other settings can still
be changed.` and `Available when both earbuds are connected`. It has no `TabItem name='Sound mode'`, no mode buttons
  and no LDAC control. Screenshot: `446-tray-pilot-a3949-one-earbud-en-light-one-earbud-main.png`.
- The panel shows `Text name='Left: 100 %'` and `Text name='Right: Unknown'`, no Sound mode group, no preset group
  and no LDAC, with Open/Quit usable; the native menu offers no Sound mode/LDAC. Screenshots include
  `*-panel-open.png`, `*-menu.png`, `*-main-after-open.png` under the `-one-earbud-` prefix.
- This closes the previously PARTIAL one-earbud A3949 UIA criterion of the review on the virtual responder; it does
  not claim a physical one-earbud device test.

### Live target switch (A3954 → A3062/A3949)

The normal A3062 EN light (64 checks), normal A3949 RU dark (58 checks) and one-earbud A3949 EN light (61 checks)
runs all begin connected to the initial A3954 virtual record and then switch through My Devices → Connect to the
saved target. The live pilot log check is `opened` after startup and `opened,closed,opened` after the switch (old
session closed first, new target opened); the final natural Quit yields `opened,closed,opened,closed`. The reopened
panel and native menu contain the new device and its state, no previous `Liberty 4 Pro` name, no previous A3954 case
battery, the new model's mode/battery set, no old preset, and no LDAC. No stale state or old-target action was
observed; no product defect was found.

### Live link loss, recovery and no command replay (W7 `virtual-fault` seam)

`pilot-fault-en-light` (27 PASS / 0 FAIL) with `OPENSCL4_PILOT_TEST_OPENER=virtual-fault` and a fresh
`OPENSCL4_PILOT_TEST_FAULT_DIR` runs the real pilot on A3954 and records every step with UIA plus screenshots:

1. Initial Ready: main Overview slider 11 (Noise Canceling); panel shows Connected with Normal/Noise Canceling/
   Transparency enabled and Noise Canceling selected (`fault-ready-main.png`, `fault-ready-panel.png`).
2. Write `drop` while the panel is open: the app log records
   `INFO openscq30_desktop::pilot_fault: pilot fault scenario requested a link drop disconnected=true`; the panel
   switches to `Reconnecting…`, keeps Liberty 4 Pro and the last battery readings, shows all three mode buttons
   disabled (Noise Canceling still `toggle=On`), Open and Quit remain enabled. Main window reports `Not connected`
   and `Reconnecting to Liberty 4 Pro` (`fault-reconnecting-panel.png`, `fault-reconnecting-main.png`).
3. Real click on the disabled Normal tile: no mode change, no pending confirmation, still Reconnecting; pilot log
   still shows the single `opened` session (`fault-recovery-held-panel.png`). With no `recover` file, a further
   wait still shows Reconnecting and no new session.
4. Write `recover`: app log records `pilot fault scenario allows reconnect`; the same panel returns to `Connected`,
   all three mode buttons enabled, Noise Canceling still On and Normal Off (`fault-recovered-panel.png`,
   `fault-recovered-main.png`); main slider still 11. Pilot log still has only the one `opened` event. The refused
   Normal command was not replayed.
5. Deliberate real Normal click after recovery is confirmed: panel Normal becomes On, Noise Canceling Off, main
   Overview slider becomes 6 (`fault-recovered-normal-panel.png`); the same session accepts new commands.
6. Explicit panel Quit: process exits naturally with code 0 (alive-before, invoked, waited, exit-code-0 checked via
   `Test-TrayQuitOutcome`; no Kill). Final log has exactly `opened,closed` (one session), one requested drop line and
   one allowed-reconnect line; no MAC-like address.

### Release lifecycle logs (W7 `openscq30_desktop::lifecycle`)

Release EN light and RU dark (92 checks each on the polished panel) are run with the existing
`RUST_LOG=openscq30_desktop::lifecycle=debug,openscq30_lib::api::connection::session=debug` selector. After the
explicit panel Quit and natural exit code 0, each log contains exactly one `installed a new transport generation=1`
and exactly `opened,released,closed` from `Get-ReleaseLifecycleEvents`:

- `DEBUG openscq30_desktop::lifecycle: release session opened`
- `DEBUG openscq30_lib::api::connection::session: installed a new transport generation=1`
- `DEBUG openscq30_desktop::lifecycle: release transport released`
- `DEBUG openscq30_desktop::lifecycle: release session closed`

Thus the release path now proves by logs: one session opened, its transport released, the session closed after the
explicit Quit, and the process exited on its own. The earlier release-log PARTIAL is closed for this scenario.

### UIA regressions previously rerun on the `ee39cd99a` exe (historical; superseded by the final exe rerun)

The four full UIA regression suites (`scripts/pilot-app-check.ps1`, updated for W7's Settings `Airplane Mode`
CheckRow) were rerun, one at a time, on the `6f0f32d13` merge exe `92082A93…`: pilot EN **895 PASS / 0 FAIL**
(1082 s), pilot RU **895 PASS / 0 FAIL** (1076 s), release EN **337 PASS / 0 FAIL** (596 s), release RU **772 PASS
/ 0 FAIL** (1068 s). Every run reports `KEYBOARD-FOCUS-FAIL=0 OTHER-FAIL=0` and exited 0. The logs are
`docs/evidence/446-app-check-{en,ru}-{checks,uia}.txt` and
`docs/evidence/446-release-app-check-{en,ru}-{checks,uia}.txt`; their screenshots are in `docs/images/446-*.png`
(including the new `446-release-settings-airplane-focus-{en,ru}.png`). The release runs verify the Settings chain
now includes the Airplane Mode CheckRow with its default On and the saved `airplaneMode=false/true` states; the pilot
runs verify the scrolled Settings page carries the Airplane Mode tray choice beside battery, sound mode and quick
presets. Previous baseline logs (pilot 894/894, release 331/766 on `cf9d853`) are superseded by these runs. All four
used `-ExePath <ee39 exe above> -EvidenceSet 446` and output dirs
`.local/tray-446/r9/final/uia-{pilot,release}-{en,ru}`. They were not rerun again on `d7c5fd329`, `927a03d07` or `c7870faab`;
these deltas have no UI string/`.po`/env/script/screenshot change (see "Final-W7 delta verification").

### Previous final-W7 delta verification (`ee39cd99a` → `d7c5fd329` → `927a03d07` → `c7870faab`, historical)

After the four UIA regressions finished on the `ee39cd99a` merge, W7 added its review-fix commit
`d7c5fd32982eaa9d0592726476a335e955a04ada` (5 files, +458/−60): legacy pending is now cleared as `ModeUnconfirmed`
with its Retry key when a same-generation snapshot removes or disables the pending mode, and the legacy tray
pending is matched by a monotonic controller submission ID echoed on `CommandFailed`/`SettingsNotApplied`, so an
earlier value-identical main-window `SetSettings` cannot settle the tray write; plus legacy/controller-ID/pilot
symmetry regressions. `git diff --stat ee39cd99a d7c5fd329` touches only `desktop/src/app/mod.rs`,
`desktop/src/app/tray.rs`, `desktop/src/controller.rs`, `desktop/src/pilot/app_modes.rs`, `desktop/ui/UI_KIT.md` —
no UI strings/`.po`/env/script/evidence-format change. W7 CI is green on `d7c5fd329`: lint 49988629422, test
49988630031, test android 49988629373, test windows 49988629386 (and on `ee39cd99a`: lint 49981720073, test
49981720097, test android 49981720211, test windows 49981720071). The W8 branch merged it as
`16a04592a8b65b535a4d77bce8bc2416eb1480a4` without conflicts and rebuilt the debug exe from that tree:
`openscl4.exe`, **121,914,368 bytes**, SHA-256
`423AF5C689890867ACC17FE661FEAFEEE108DBCF11CF2B0B5A8B4B5EBA861CF5`, mtime 09:39:48; build exit 0 (182 s). **All
eight tray/transition runs were repeated on that exe** — 574 PASS / 0 FAIL again (92, 92, 90, 90, 64, 58, 61, 27) —
and their logs/screenshots were copied over the ee39 ones. The four UIA regressions were **not** rerun on it; they
remain the `ee39cd99a` runs (895/895/337/772 PASS, 0 FAIL) on `92082A93…`. No UI/string/`.po`/env/script change
separates those exes.

The W7 commit `927a03d07e4e9abd1cca081f24f9f21071661704` (4 files, +22/−4: `desktop/ui/tray_panel.slint`,
`desktop/tests/tray_panel.rs`, `desktop/ui/{GUIDE,UI_KIT}.md`) replaces the battery tile's `min-height: 68px * scale`
with `height: max(68px * scale, content.preferred-height)` and adds height-bound tests (≤68.75 px at 100 %,
≤85.75 px at 125 %; measured 68/85). W7 CI is green on it: lint 50006045848, test 50006045888, test android
50006045984, test windows 50006045831. The W8 branch merged it as
`bf48f6c93d5b546eb947d49f6cfd561400b9b95d` and rebuilt the debug exe: `openscl4.exe`, **121,912,832 bytes**,
SHA-256 `F9ED116DAE598E53E8116C9EDB54638B5B335A05C43990B89713E98BB366EB3E`, mtime 11:06:41, build exit 0 (242 s).
**All eight tray/transition runs were repeated again on that exe**: 574 PASS / 0 FAIL (92, 92, 90, 90, 64,
58, 61, 27), with the tile text bounds measured at 85 physical px = 68 logical (was 177 = 141.6 logical in the
three-battery rows). The panel heights changed by only 5–10 physical px (470×771, 470×686, 470×503, 470×368,
470×590) rather than the estimated ~37 logical px; the device card's UIA group is still 307 physical px high (was 317) with ~97 physical px below the tile row (the c7870faab follow-up below fixed this). The four UIA regressions were not rerun
on this exe; they remain the `ee39cd99a` runs (895/895/337/772 PASS, 0 FAIL) on `92082A93…`, and the delta touches
only the tile height, tests and docs (the UIA regressions never open the tray panel).

The final W7 commit `c7870faab47b5125f2d61ddf909c1b68ec4b9e28` (4 files, +37/−10) fixes the remaining tall card: the
identity row gets `min-height: 80px * scale`; at `Theme.content-scale <= 1.0` the battery row is a plain
`HorizontalLayout` instead of the `FlexboxLayout` whose taffy preferred height was ~100 logical px; above 1.0 the
wrapping `FlexboxLayout` stays so long translations still wrap; its test now also asserts device-card height ≤181
logical px at 100 % (measured 180, was 212) with the existing tile bounds, and UI_KIT/GUIDE are updated. W7 CI is
green on it: lint 50021407293, test 50021407300, test android 50021407288, test windows 50021407324. The W8 branch
merged it as `d1b81c8ab8b074a5379f4a294d3b4b9787622981` and rebuilt the debug exe: `openscl4.exe`, **122,058,752
bytes**, SHA-256 `DBC601AE4FF741FE3A64DB4157945383A5612FD8299C0C7F883B3AE010AFF42D`, mtime 12:36:20, build exit 0
(232 s). **All eight tray/transition runs were repeated on this final exe**: 574 PASS / 0 FAIL (92, 92, 90, 90, 64,
58, 61, 27). The battery tile stays 85 physical px = 68 logical and the device-card UIA group is **225 physical px =
180 logical** (was 307 physical px at 927 and 317 at d7c5); the gap below the tile row is 15 physical px (was ~97).
The measured panel heights are 470×689 (release A3954), 470×604 (pilot A3954), 470×508 (fault and A3062), 470×373
(A3949 two-earbud and one-earbud): versus `927a03d07` that is −82 physical px for the three-battery rows and the
fault, and +5 px for the single-battery A3062/A3949 rows (returning them to the d7c5 values 508/373); versus
`d7c5fd329` release/pilot/fault are −92 physical px and A3062/A3949 unchanged. This is larger than the predicted
~40 physical px reduction to ~730 — the actual measured values are reported. The four UIA regressions were not
rerun on this exe; they remain the `ee39cd99a` runs (895/895/337/772 PASS, 0 FAIL) on `92082A93…`; `c787` touches
only the battery-row layout (Slint), tests and docs and does not touch main/settings or the tray panel surfaces
those regressions exercise.

### Local gates (previous c787 iteration)

- `cargo build --locked -p openscq30-desktop --bin openscl4` — exit 0 (232 s; 122,058,752 bytes, SHA-256
  DBC601AE…), from the merged tree at `d1b81c8ab` with `CARGO_TARGET_DIR` outside the worktree,
  `CARGO_BUILD_JOBS=3`, `CARGO_INCREMENTAL=0`.
- `cargo fmt --all --check` — exit 0 on `d1b81c8ab`.
- W7's own CI on the final base `c7870faab` is green for lint (50021407293), test (50021407300), test android
  (50021407288) and test windows (50021407324), so the W7 Rust/UI tests (including the battery-card and tile height
  bounds), clippy and fmt gates passed there; they were not rerun locally on the merged tree. (The local Rust gate
  on `a675adc93` was 1065 passed / 0 failed / 2 ignored; W8 changes no Rust code.) The preceding `927a03d07` was
  green too: lint 50006045848, test 50006045888, test android 50006045984, test windows 50006045831; `d7c5fd329`:
  lint 49988629422, test 49988630031, test android 49988629373, test windows 49988629386.
- `python -B -m unittest discover -s scripts/tests` — **Ran 146 tests, OK** (83.4 s; `test_tray_panel_check.py` 18
  tests, `test_uia_delete_confirmation.py` 15 tests).
- `python -B scripts/model_parity_surfaces.py --check` — `model parity surface gate: green`.
- `git diff --check` — exit 0.
- PowerShell parser (`System.Management.Automation.Language.Parser::ParseFile`) on `scripts/tray-panel-check.ps1`,
  `scripts/tray-check-helpers.ps1`, `scripts/pilot-app-check.ps1`, `scripts/uia-postconditions.ps1` — 0 errors.
- Prettier 3.9.10 `--check` on `desktop/ui/GUIDE.md` and this report — OK.
- New/changed source lines and committed evidence contain no literal machine path; the source assertion matches drive-path shape via a regex without spelling a machine path, and scrub tests use synthetic fixture paths only. Pre-existing template target-directory examples in `pilot-app-check.ps1` comments are unchanged and are not committed evidence.

### CI (previous c787 iteration)

- W7's final base `c7870faab` CI is green: lint 50021407293, test 50021407300, test android 50021407288, test
  windows 50021407324. The preceding `927a03d07` is green too: lint 50006045848, test 50006045888, test android
  50006045984, test windows 50006045831; `d7c5fd329`: lint 49988629422, test 49988630031, test android 49988629373,
  test windows 49988629386; `ee39cd99a`: lint 49981720073, test 49981720097, test android 49981720211, test windows 49981720071.
- The final W8 revision (merge `d1b81c8ab8b074a5379f4a294d3b4b9787622981` plus this evidence/report commit) is pushed
  to PR #463; its CI run URLs/statuses are recorded in the PR body and PR checks after the push. The Linux CI `test`
  workflow with `dbus-run-session` is the only available Linux execution; it is not a live Linux shell observation.
- Earlier revisions of PR #463 were green too: `f76db2270` — lint 49825282246, test 49825282217, test windows
  49825282204; report-only `786bde9be` — lint 49815551230, test 49815551124, test windows 49815551023; `1d77d5fe8`
  — lint 49810075935, test 49810076015, test windows 49810075946.

## Final acceptance on W7 a9957aa1 (W8 merge d0b48a3e, 2026-12-19)

- **Revisions.** Final W7 base: `a9957aa10182af7b1355bd8a6d7f21255af37585` (test-only sync commit on
  `fdb095b7b`; product code equals `fdb095b7b`). Clean merges into `codex/tray-446-acceptance`:
  `0ff3a9de60b3c57d19b2daf8a06a159a112bb890` (W7 `fdb095b7b`) and
  `d0b48a3ed5e07b260a158a38abea4f7853579148` (test-only W7 `a9957aa10`). W8 changes no product Rust code; the final
  evidence/report commit adds only `docs/`. W7's own CI on `a9957aa1` is 4/4 success: lint
  [50432788000](https://github.com/SckraT/OpenSCL4/actions/runs/50432788000), test
  [50432788005](https://github.com/SckraT/OpenSCL4/actions/runs/50432788005), test android
  [50432787955](https://github.com/SckraT/OpenSCL4/actions/runs/50432787955), test windows
  [50432788333](https://github.com/SckraT/OpenSCL4/actions/runs/50432788333). The previous CI run on `fdb095b7b`
  failed one Linux unit-test timing assertion (`a_deferred_mode_retry_runs_after_the_pending_preset_fails` observed
  the preset frame before the worker sent it); the test-only `a9957aa10` waits for that frame, and the final CI on
  `a9957aa1` is green.
- **What changed in W7 since `256790156`.** The post-review S1/F4/F5/T1 P2 work remains as described in the
  history below: S1 typed command identity/ordering and banner watermarks; F4 per-record quick-preset revision;
  F5 truthful/hedged notices across all 15 `.po`; T1 main-window mode Retry independent of the tray notice owner,
  deferred behind a pending preset, revalidated against confirmed state including partial preset prefixes and new
  main choices, with immediate host redraw. The second independent review (Minimax, 2026-12-19) added five P2 fixes:
  library Retry keeps its action when clicked while a command is busy (no fresh submission is spent on a refused
  click); a per-revision watermark at the shared view event handler rejects older watcher snapshots after typed
  completions (modes, tray mode, audio, settings); `commands::submit` and `settings::submit_sleep_audio` preserve
  `RejectedBeforeWrite` through `wait_with_admission_and_revision` and show the Refused banner tone; tray quick
  presets are disabled whenever the library cannot admit them (`write_ready()`), with immediate panel/menu redraw
  when a profile or Retry makes the library busy; and the modular pilot's newly wired optional tray menu sections
  and composition switches are Windows-only, preserving the pre-W7 Linux pilot behaviour (saved values untouched).
  Regression tests include `review_463_retry_busy`, `review_463_profile_busy`, `review_463_older_snapshot`, the
  real-session admission tests and both-platform preference tests. Independent review of the fixes ended PASS:
  Standards on `e353133de`, Spec on `fdb095b7b`, Adversarial on `fdb095b7b` after immediate redraw; local desktop
  suite 676 lib + 55 integration = 731 passed, 0 failed, clippy/fmt/core/workspace OK.
- **Final binary build.** From the W8 worktree at `d0b48a3ed`, isolated target outside the worktree,
  `CARGO_BUILD_JOBS=1`, `CARGO_INCREMENTAL=0`, `cargo build --locked -p openscq30-desktop --bin openscl4` — exit 0
  in 3m 40s; exe timestamp 2026-12-19 06:38:26 local (rebuilt from the final merged tree; this exact binary was used for all runs below). `openscl4.exe`: **122,105,856 bytes**, SHA-256
  **`E83A35D55C113FDF78784159579EC9D123959C6E4711ED328B186D00F3D94D60`**.

### Final eight tray/transition runs on the E83A35 exe (all exit 0, first attempt, 0 FAIL)

| Run                               | Scope                                                                                                | Result                     |
| --------------------------------- | ---------------------------------------------------------------------------------------------------- | -------------------------- |
| `release-en-light`                | `-Mode release -Language en -Theme light`                                                            | **92/92** (0 FAIL), 57.1 s |
| `release-ru-dark`                 | `-Mode release -Language ru -Theme dark`                                                             | **92/92** (0 FAIL), 55.3 s |
| `pilot-en-light`                  | `-Mode pilot -Language en -Theme light`                                                              | **90/90** (0 FAIL), 54.5 s |
| `pilot-ru-dark`                   | `-Mode pilot -Language ru -Theme dark`                                                               | **90/90** (0 FAIL), 54.7 s |
| `pilot-a3062-en-light`            | `-Mode pilot -Device A3062 -Language en -Theme light -EndWith panel`                                 | **64/64** (0 FAIL), 26.4 s |
| `pilot-a3949-ru-dark`             | `-Mode pilot -Device A3949 -Language ru -Theme dark -EndWith panel`                                  | **58/58** (0 FAIL), 20.9 s |
| `pilot-a3949-one-earbud-en-light` | `-Mode pilot -Device A3949 -PilotOpener virtual-one-earbud -Language en -Theme light -EndWith panel` | **61/61** (0 FAIL), 21.5 s |
| `pilot-fault-en-light`            | `-Mode pilot -Scenario fault -PilotOpener virtual-fault -Language en -Theme light`                   | **27/27** (0 FAIL), 29.5 s |

Total: **574 PASS / 0 FAIL** on the final exe; all eight passed on their first attempt (no discarded attempt in this
round). All runs used `-ExePath <isolated target>/debug/openscl4.exe -EvidenceSet 446`, outputs under the
worktree's `.local/tray-446/r15/final/<run>` and were copied to `docs/evidence/446-tray-*-{checks,uia}.txt` and
`docs/images/446-tray-*.png` (16 logs, 97 PNGs). The earlier flake on `A99DDE…` is historical and recorded below.

### Final four UIA regression suites on the E83A35 exe

| Run        | Command                       | Result                          |
| ---------- | ----------------------------- | ------------------------------- |
| pilot EN   | `-Language en`                | **895 PASS / 0 FAIL**, 1071.3 s |
| pilot RU   | `-Language ru`                | **895 PASS / 0 FAIL**, 1072.3 s |
| release EN | `-ReleaseWindow -Language en` | **337 PASS / 0 FAIL**, 591.3 s  |
| release RU | `-ReleaseWindow -Language ru` | **772 PASS / 0 FAIL**, 1057.9 s |

All four exited normally with `KEYBOARD-FOCUS-FAIL=0 OTHER-FAIL=0`; total **2899 PASS / 0 FAIL**. They used
`-ExePath <isolated target>/debug/openscl4.exe -EvidenceSet 446`, output dirs
`.local/tray-446/r15/final/uia-{pilot,release}-{en,ru}`. Their logs (`446-app-check-{en,ru}-{checks,uia}.txt`,
`446-release-app-check-{en,ru}-{checks,uia}.txt`) and screenshots were copied into `docs/evidence` and
`docs/images`; `docs/images/446-*.png` remains **368** files (99 tray + 269 UIA screenshots).

### Final local gates on the W8 merged tree

- W7 final local gates: `cargo test --locked -p openscq30-desktop` — **676 lib unit + 55 integration = 731 passed,
  0 failed**; `cargo clippy --locked -p openscq30-desktop --all-targets -- -D warnings` — OK; core
  `openscl4-session`/`openscl4-transport-mock`/`openscq30-lib` tests and workspace check — OK; Python script suite —
  **128 tests OK** (46.0 s); `cargo fmt --all -- --check`, `git diff --check`, Prettier — OK.
- W8 local gates: `python -B -m unittest discover -s scripts/tests` — **Ran 146 tests, OK**; model parity surface gate
  — green; PowerShell parser on the four acceptance scripts — 0 errors; Prettier on this report and
  `desktop/ui/GUIDE.md` — OK; `git diff --check` — exit 0.
- Final W8 CI statuses for the evidence commit will be recorded in PR #463 and GitHub checks after the push (the
  code/tree revision is `d0b48a3ed`; W8 changes only `docs/` on top).

## Requirement map (#446)

| Requirement                                                                                                                              | Where/how verified                                                                                                                                                                                                                                                                                                                                                                                                                                 | Result                                                                               | Evidence kind                                                       |
| ---------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------ | ------------------------------------------------------------------- |
| Extend `pilot-app-check.ps1` or add an isolated scenario per `desktop/ui/GUIDE.md`; real release demo path and modular `--desktop-pilot` | `scripts/tray-panel-check.ps1` documented in GUIDE; eight runs above on the W7 base                                                                                                                                                                                                                                                                                                                                                                | PASS                                                                                 | Real Windows UIA + OS input; release demo / pilot virtual transport |
| Real tray click opens panel; repeated click, Escape and outside click close; child click does not close                                  | All seven regular runs (six original + one-earbud): taskbar/overflow icon, real Win32 click, panel window/UIA, Escape/outside/titlebar click, child-tile click in mode-capable runs. The focused fault run checks its panel-only tray click, ignored disabled Normal click, drop/recover and panel Quit (no Escape/outside/titlebar/child-click checks).                                                                                           | PASS                                                                                 | Real Windows shell/UIA; real mouse/keyboard                         |
| Native right-click menu; device/battery/mode/preset items; no LDAC; close by Escape; Open item restores main                             | All seven regular runs; the focused fault run exercises the panel only (no native-menu checks). Real `#32768` popup, `MN_GETHMENU`/`GetMenuStringW`, screenshots `*-menu.png`; no LDAC check                                                                                                                                                                                                                                                       | PASS                                                                                 | Real Windows native menu via Win32 API; UIA popup identity          |
| Tab/keyboard activation, visible focus, accessible names/roles/states                                                                    | Every original/one-earbud run: Tab walk, focus screenshots; Space/Enter preset and mode runs as before; A3062 Space mode; A3949 no mode/preset controls                                                                                                                                                                                                                                                                                            | PASS for available controls                                                          | Real Windows UIA + real keyboard                                    |
| Open button/menu item and second app launch restore main; explicit Quit exits naturally                                                  | All seven regular runs cover Open, second launch and panel/menu Quit via `Test-TrayQuitOutcome` (alive, invoked, exited while awaited, code 0; forced/non-zero fail). The focused fault run covers only natural panel Quit/exit-code-0 and its log; no Open/menu/second-launch checks.                                                                                                                                                             | PASS                                                                                 | Real Windows UI/mouse/keyboard + process exit outcome               |
| Logs confirm one session until exit and transport release after exit                                                                     | Pilot runs: exact `opened,closed` (A3954), `opened,closed,opened,closed` (target switches), fault `opened,closed` plus one drop/reconnect; release runs: one installed transport + lifecycle `opened,released,closed` after natural Quit                                                                                                                                                                                                           | **PASS** (pilot and release; earlier release PARTIAL closed)                         | Pilot log, release lib/lifecycle debug log, process exit            |
| Battery, modes, hidden-window preset application; fresh main window agrees; no tautological compare                                      | A3954 release/pilot: pre-hide 7/11 → Normal 6 after Open; one-earbud A3949: 1 earbud badge, left 100 %, right dash, unavailable note; A3062 single battery/modes; A3949 no modes                                                                                                                                                                                                                                                                   | PASS for observed scopes                                                             | Real UIA + virtual/demo transport                                   |
| No LDAC in panel/menu; LDAC stays on supported device page; disabled settings sections apply without restart                             | Panel/menu no LDAC in all seven regular runs (the focused fault run has no native-menu/LDAC assertion); A3954 (4 runs) and A3062 positive Overview + Sound and effects LDAC checks + 5 `ldac-page.png`; Settings tray-item controls have no LDAC only in the 4 A3954 Settings-phase runs; disabled sections effect A3954 only; A3949 has no LDAC feature (no positive page check; panel/menu absence checked)                                      | PASS                                                                                 | Real Windows UIA; native menu API; live Settings interaction        |
| A3062, A3954, A3949 virtual scenarios: one earbud / unsupported modes / no ANC on A3949 / EQ preservation A3062                          | A3954/A3062/A3949 normal runs: A3949 two-earbud no modes/ANC, no LDAC feature; A3062 single battery/3 modes/no Airplane + positive LDAC; **A3949 one-earbud via W7 `virtual-one-earbud`**: main badge/left 100 %/right —/unavailable note, panel Left 100 %/Right Unknown, no Sound mode/ANC/LDAC/presets; A3062 EQ preservation still session/headless + existing model-page UIA, not tray readback                                               | **PASS for one-earbud A3949 UIA**; A3062 EQ preservation session/UIA-model-page only | Real UIA for panel/main; virtual transport; headless/session tests  |
| A3062/A3949 target switch via My Devices; panel/menu show new target, no stale old state; one old session closed and new opened          | A3062 EN, A3949 RU and one-earbud A3949 EN: live log `opened` → `opened,closed,opened` → final `opened,closed,opened,closed`; panel/menu new target only, no `Liberty 4 Pro`/old case battery/modes/presets                                                                                                                                                                                                                                        | PASS                                                                                 | Real UIA + panel/menu + live log                                    |
| Live link loss: Reconnecting/Disconnected, actions disabled, pending cleared; recover → Ready; no lost-command replay; one session       | W7 `virtual-fault` focused run (27 checks): panel Reconnecting with three disabled mode tiles, main Not connected/Reconnecting, disabled Normal click ignored, no pending, held state no new session; recover → Connected/enabled, Noise preserved, slider 11, events still one `opened`; deliberate Normal click → 6; natural exit 0, `opened,closed`, one drop + one reconnect                                                                   | **PASS**                                                                             | Real UIA + real click + W7 fault log + screenshots                  |
| EN/RU light/dark themes                                                                                                                  | Original 6-run matrix (release EN light/RU dark, pilot EN light/RU dark, A3062 EN light, A3949 RU dark) + one-earbud EN light + fault EN light                                                                                                                                                                                                                                                                                                     | PASS for covered configurations; fault/one-earbud EN only                            | Real Windows UIA + screenshots                                      |
| 100/125/150/200 % scaling, long strings/navigation, work boundaries, multiple monitors                                                   | Real host 125 % DPI, app content scale 100 % in tray runs; existing UIA regressions cover content scales 100/110/125 and long-string/navigation checks; other scales/multi-monitor headless only                                                                                                                                                                                                                                                   | PASS observed 125 %; others headless                                                 | Real Windows 125 %; W2/W3 table tests                               |
| Linux: registration, close-to-tray, restore, quit, no-host contract #268 preserved; no compile-as-proof                                  | No local Linux shell runtime (only dormant docker-desktop, no Docker daemon pipe, no dbus-daemon/Xvfb/podman). W7's second-review fix keeps the modular pilot's previous Linux behaviour: new optional tray menu sections and composition switches are Windows-only, the release path is untouched, and saved `trayItems` stay intact. Linux CI `test` (`dbus-run-session`) on W7 `a9957aa1` passed; not locally witnessed as a live Linux desktop | CI only; shell not observed locally                                                  | CI Linux tests; static cross-platform/headless                      |
| Evidence: reproducible commands, source/binary SHA, clean logs/screenshots, scripts tests, CI                                            | This report, `docs/evidence/446-tray-*`, `docs/images/446-tray-*`, 18 tray tests / 146 suite, local gates and CI; logs scrubbed, panel screenshots tooltip-free                                                                                                                                                                                                                                                                                    | PASS                                                                                 | Evidence/report                                                     |

## Defects and fixes

1. **First tray click opened a clipped panel (found by W8 acceptance; fixed in W7 #445).** On the earlier W7 head
   `0d622256c4917ee346c2c27e4c24e6e1fb2b94a4` the first real click opened 470×195 physical while content needed
   470×631/470×546, clipping modes/presets/Open/Quit until a hide/reopen. Fixed in
   `cf9d853c93c413931d9f6b0c6e5e0da0d27f357f` with the first-show layout regression tests; the final W7 base retains
   that fix. The seven regular tray runs report `fits=True` at the full heights above with no recovery path;
   the focused fault run saves an evidence crop measuring 470×508 and checks transitions and natural Quit, but
   asserts neither the crop size nor content-fit.
2. **Stale pilot Settings assertion after W7 wiring** (W8 test maintenance before this round): `pilot-app-check.ps1`
   asserted the pre-wiring absence of tray-item settings; replaced by positive Battery/Sound mode/Quick presets
   checks with no LDAC. The four UIA regressions rerun on the W7 Settings passed 895/895/337/772 with no failures.
3. **Earlier review fixes retained:** fresh main state (Normal 6 vs pre-hide 7/11), honest LDAC coverage (A3954 and
   A3062 positive; A3949 no LDAC feature), clean `panel-open` screenshots (shell `Xaml_WindowedPopupClass`
   `PopupHost` tooltip polled/waited; all six original plus one-earbud `panel-open` overlapping-popup count 0 and
   visually inspected), strict empty preset groups, Settings scope (only 4 A3954 Settings-phase runs),
   `forcedTermination` removed, no literal machine path in the added/changed source assertion (regex shape check), `Wait` up to 8 s
   with one retry for a transient tray-settings save.
4. **Round-3 overall review (F-P1…F-P5) addressed in the W7-seam commit in this round:**
    - F-P1 blocker one-earbud A3949: W7's `virtual-one-earbud` seam plus the new one-earbud scenario (main badge/left
      charge/right dash/unavailable note, panel left/right Unknown, no Sound mode/ANC/LDAC/presets) — **closed live**;
    - F-P2 release lifecycle: W7 lifecycle debug lines included via existing `RUST_LOG`; release EN/RU prove
      `opened,released,closed` once after natural Quit — **closed** (no release-log PARTIAL remains);
    - F-P3 live transition: target switch checks on A3062/A3949 and one-earbud runs; W7 `virtual-fault` link-loss →
      Reconnecting/disabled → recover → Ready, pending/refused click, no replay, one session — **closed**;
    - F-P4 report Settings scope corrected (Settings tray-item controls only where the Settings phase runs, i.e. the
      four A3954 runs; A3062/A3949 only panel/menu);
    - F-P5 the added/changed test source lines no longer contain a literal machine path; regex drive-path assertion and
      synthetic scrub fixtures only (pre-existing template target examples in script comments are not evidence).
5. **One transient settings-save flake** was seen once earlier (presets checkbox save); the wait/retry hardening was
   added and all current tray runs pass. No W7 seam defect was found in the new scenarios.
6. **One transient tray-run attempt was discarded and rerun.** On the `0aa0e07c4` merge (`3ae7e9d3a`) the first
   `release-en-light` attempt ended 79 PASS / 8 FAIL: after the real click on the Noise Canceling tile the panel was
   no longer reported visible/foreground and the dependent preset/Open checks failed; the process stayed alive.
   The immediately repeated run and all other runs at that base passed (574/0), as did the full sets at `ee39cd99a`,
   `d7c5fd329` and the final `c7870faab` exe. The failed attempt is not counted as PASS; no code changed between it and the
   passing repeat, and no causal attribution is made (the pending change touches the shared mode path but does not
   hide the panel).

7. **One transient previous-final tray attempt was discarded and rerun (R13 on `A99DDE…`).** On the previous
   final `A99DDE…` exe the first `pilot-en-light` tray run ended 89 PASS / 1 FAIL (`Tab moves keyboard focus through
every enabled panel control and never leaves the app`); the immediate repeat passed **90/90**, all other final
   tray runs passed (574/0 total), and that round's pilot UIA passed 895/0. No code changed between attempts; the
   failed attempt is not counted. In the current R15 round all eight tray runs passed on first attempt (574/0) and
   all four UIA suites passed (2899/0); no attempt was discarded.

## What is not verified / unavailable

- **Linux shell runtime (#277).** No usable local Linux runtime (WSL only has dormant `docker-desktop`, Docker
  daemon pipe absent, no `dbus-daemon`/`Xvfb`/`podman`). StatusNotifier registration, Linux tray menu, close-to-tray
  and no-host fallback are not observed locally; Linux CI (`test`, `dbus-run-session`) is the only available check
  and a green compile/CI is not presented as real Linux desktop evidence. W8 changes no product code. W7's
  second-review fix keeps the modular pilot's previous Linux behaviour by gating the new Windows pilot menu wiring:
  on Linux no newly wired optional tray menu sections or composition switches are published (the pre-W7 hidden
  state), saved `trayItems` are left as stored, and the release path is untouched; the pilot Linux code is not
  claimed unchanged, only its observable pre-W7 behaviour.
- **Physical Bluetooth, real devices, packaging (#275/#277).** All states are demo/virtual/fault responders; no real
  radio write, hardware one-earbud state, link loss or package artifact was exercised.
- **Other display scales/monitors and content scales.** Real host is one 2560×1440 @125 % display; 100/150/200 %,
  mixed-DPI transitions, negative second-monitor coordinates, multi-monitor placement are headless/table W2/W3
  evidence only. App content scale in tray runs is 100 %; the UIA regressions rerun on the final `E83A35…` exe
  cover 100/110/125 % content scale and 800×600/1280×820 main-window geometry (the earlier `ee39cd99a` set is superseded).
- **One-earbud/fault language coverage.** One-earbud A3949 run is EN light; normal A3949 RU dark remains the
  two-earbud virtual state. Fault/recovery focused run is EN light (script validates EN for its UIA labels); RU fault
  wording was not separately run.
- **A3062 equalizer preservation** remains covered by session/headless tests and the existing pilot model-page UIA
  (Sound mode tiles/factory presets), not re-measured as a tray readback after mode changes.
- **Remaining transient protocol states.** Pending/selected/partial/NotConfirmed notices, mid-preset interruptions
  and concurrent discovery races not exercised by the deterministic drop/recover seam remain headless/software-
  rendered evidence (`docs/images/441-*`, W1/W3/W5/W6/W7 tests). The live fault scenario checks the specific
  Reconnecting/disabled/refused-write/no-replay path above.
- **Native menu accessibility representation.** UIA exposes the `#32768` popup as a Pane with no children on this
  host; the scenario reads real HMENU items via the documented Win32 menu API, clicks top-level Open/Quit with real
  mouse coordinates and screenshots. Submenu items themselves were not clicked via the native menu (routing covered
  headlessly); the fault scenario exercises the panel rather than a native menu action during recovery.
- **Previous iteration only:** earlier UIA sets were not rerun on `c7870faab`/`256790156`; they were rerun again
  on the final `E83A35…` exe: pilot EN/RU 895/895, release EN/RU 337/772, all 0 FAIL (see "Final acceptance on W7
  a9957aa1").

## Evidence files

- Tray logs (checks + scrubbed UIA/observation logs): `docs/evidence/446-tray-{release-en-light,release-ru-dark,
pilot-en-light,pilot-ru-dark,pilot-a3062-en-light,pilot-a3949-ru-dark,pilot-a3949-one-earbud-en-light,
pilot-fault-en-light}-{checks,uia}.txt` (16 files).
- Tray screenshots: **99 files matching `446-tray-*.png`** under `docs/images/446-tray-*.png`: **97** generated by
  the eight final runs — A3954 release/pilot: 17 each (12 previous plus `settings-tray-choices`,
  `panel-airplane-hidden`, `menu-airplane-hidden`, `panel-airplane-restored`, `menu-airplane-restored`); A3062: 8;
  A3949 normal: 6; one-earbud A3949: 7 including `*-one-earbud-main.png`; fault: 8 including
  `*-fault-{ready,reconnecting,recovery-held,recovered}*.png` — plus the two `446-tray-restored-{en,ru}.png` from the
  pilot UIA regression tray phase. Total `docs/images/446-*.png` = **368** (99 tray + 269 UIA regression
  screenshots, including the new `446-release-settings-airplane-focus-{en,ru}.png`).
- UIA regression evidence (final rerun on the `E83A35…` exe): `docs/evidence/446-app-check-{en,ru}-
{checks,uia}.txt`, `docs/evidence/446-release-app-check-{en,ru}-{checks,uia}.txt` and their `docs/images/446-*.png`
  (pilot 895/895, release 337/772, 0 FAIL; see Final acceptance above). Earlier sets are superseded.
- Pre-fix defect reproduction log (old `0d622256c`): `docs/evidence/446-pre-fix-first-show-0d622256c.txt`.
- Key new screenshots for review: `446-tray-pilot-a3949-one-earbud-en-light-one-earbud-main.png`,
  `446-tray-pilot-a3949-one-earbud-en-light-panel-open.png`,
  `446-tray-pilot-fault-en-light-fault-ready-panel.png`,
  `446-tray-pilot-fault-en-light-fault-reconnecting-panel.png`,
  `446-tray-pilot-fault-en-light-fault-recovery-held-panel.png`,
  `446-tray-pilot-fault-en-light-fault-recovered-panel.png`,
  `446-tray-pilot-fault-en-light-fault-recovered-normal-panel.png`.
