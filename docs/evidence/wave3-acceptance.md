# #312 wave 3 integration: merged-tree acceptance

Historical screenshot paths and filename patterns refer to the [UIA archive](screenshots.md).

The verified revision is `1262187e5` (branch `codex/wave3-integration`), the merged tree of the six wave-3 pull
requests on base `345b4ddc23b1ca78d6a967109db88c55cc1268cc` (origin/master). The evidence commit adds the files this
document and the UI Automation runs name; no product or test file differs from that revision. The branch was merged
locally in this worktree; no pull-request branch and no `master` was changed, and nothing was merged or closed upstream.

All results belong to the virtual transport unless a line says otherwise; no physical device is part of this ticket.

## Merged tree and its integrity

| Change                                               | Branch tip  | Merge commit | Pull request | Product area in this tree                                                                            |
| ---------------------------------------------------- | ----------- | ------------ | ------------ | ---------------------------------------------------------------------------------------------------- |
| #344 equalizer chart ends on the outer bands         | `41bbd962a` | `5402ea87e`  | #348         | `desktop/ui/pages/equalizer.slint`, `desktop/src/equalizer.rs`, chart tests, UIA screenshots         |
| #341 two-column breakpoints follow the content scale | `aaef6ee1b` | `72baee2d9`  | #347         | `desktop/ui/app.slint`, `responsive_layout` tests, UI_KIT breakpoint rows                            |
| #345 disabled state announced by the shared controls | `d2531f20e` | `03db5e5e2`  | #352         | `accessible-enabled` on `Button`, `Segmented` options and `RangeSlider`; headless announcement tests |
| #346 release-window keyboard chain                   | `9acd84dbd` | `af53b4648`  | #351         | release window focus chain, `-ReleaseWindow` UI Automation mode, release-window test                 |
| #343 breadcrumb centred by its layout                | `1fadd74cb` | `97be64ec0`  | #349         | `desktop/ui/shell.slint` `PageHeading`, `page_heading` test                                          |
| #342 device cards grow with the content scale        | `57aadd4fb` | `f0271ae04`  | #350         | `desktop/ui/pages/devices.slint` card grid, `device_cards` tests                                     |

- Every branch tip above is an ancestor of `1262187e5`; the merge order is the recommended
  #344 → #341 → #345 → #346 → #343 → #342.
- The four integration fix commits are part of the verified revision: `09b200095` repairs a semantic conflict in
  `scripts/pilot-app-check.ps1` and names the release-window evidence; `2ea7233da` keeps #346's headless keyboard-chain
  test off the #341 content-scale fold; `3a1ea923e` scrolls the folded Settings page before #345's disabled-state read; and `1262187e5` re-anchors the release-window keyboard walk after the fold.
- The shared UI Automation scenario now holds 456 check statements: the wave-2 482 checks per language plus the
  deltas of the six branches (89 from #341, 84 from #343, 108 from #342, 12 from #345 and the 53 release-window checks
  of #346; #344 adds no check statement). The merged pilot run therefore executes 775 checks per language and the
  release-window run 53 checks per language; both numbers are exactly the union, so no branch's check was dropped.

## Conflict resolutions

Only three files conflicted during the six merges; the integration changed no other product file while merging.

### `scripts/pilot-app-check.ps1`

All six branches extended the shared scenario. #341, #343 and #342 each inserted a new phase with the same number
`10h`, and #345 and #346 add checks inside existing phases (no new number); #344 does not change the script. The
merged comment header keeps all three blocks as `10h` (#341 two-column pages), `10i` (#343 breadcrumb) and `10j`
(#342 device cards), and the three scenario blocks run in that order after the grid phase. The branches' evidence-set
example lines all stay.

The text merge also produced a semantic conflict it could not see: #342 and #346 each append their own process name to
the `finally` block's cleanup array, so the merged file carried two `foreach` headers and no longer parsed. `09b200095`
makes it one array with both names (`devicesProcess`, `releasePageProcess`).

`09b200095` also gives a release-window run of a committed set its own log names
(`<EvidenceSet>-release-app-check-<language>-{checks,uia}.txt`) while the release screenshots keep their `release-*`
names, so one set holds both scenarios of one merged tree.

### `desktop/src/accessibility.rs`

#345 rewrote the module's documentation paragraph and added the disabled-state tests, #343 added the `page_heading`
module and its geometry sentence, #342 added the `device_cards` module. The merged file keeps all of them: the
paragraph names the disabled state and the breadcrumb geometry, and the module list is `progress_bar`, `shared_input`,
`button` (with the #345 disabled test), `segmented_choice` (enabled and disabled), `dropdown_row`, `range_slider`
(enabled, disabled and the comma-decimal language), `settings_row`, `page_heading` (#343) and `device_cards` (#342).

### `desktop/ui/UI_KIT.md`

The states table is #345's semantic rewrite (the `Segmented` options and the `RangeSlider` announce
`accessible-enabled`). #342 adds the device card to the device-landmark row, so the row reads "Device hero,
quick-toggle panel, device card" with "so the hero, the toggles and each card are separate landmarks". #346's
focus-chain wording and #341's scaled breakpoint rows merged without conflict. Prettier reports the file clean.

### #341 × #346 interaction (test only)

#346's release-window keyboard test walks the Settings page with Tab and Space and expects to reach each shared
control. Walking the page also presses Space on the content scale choices, and #341's breakpoints fold the page into
one column at 125 %; the fold swaps the page's layout branches and the headless backend drops the walk's focus back to
the sidebar, so the Palette Swatch check failed on the merged tree (the #346 branch never folded the page). `2ea7233da`
gives the headless test a 1600 x 900 window, wide enough that every content scale the walk selects keeps the
two-column arrangement. The release-window UI Automation scenario hit the same fold on the real window: it chooses
125 % and then walks the page with Tab, and the layout swap dropped the focus the choice left behind, so the Swatch
and the controls after it failed on the merged tree. `1262187e5` re-anchors the walk on the page's visible Theme
choice after the fold (the technique the scenario's arrow-key step already uses), so the chain stays on the folded
page; the probe for the fix shows Tab then reaching 100 % → 110 % → 125 % → Purple → Sage → Rose → device colour →
sound modes → badge → app language → tray. The fold keeps its coverage in the `responsive_layout` tests and in the
UI Automation scenario's #341 phase as well.

### #341 × #345 interaction (scenario only)

#345's disabled-state check reads the Settings page's home-screen action after the active record is forgotten, when the
window has no connection. The phase runs in the main scenario's window, whose saved content scale the earlier settings
phase set to 125 %; #341 folds that page into one column, and the Home screen panel with the action then sits below the
viewport and the accessibility tree exposes it only after the page is scrolled — the same behaviour the #341 phase's
own home-screen editor step records. The check now scrolls the page to the action before reading its announced state
(`3a1ea923e`; no product code changed). Without the scroll the action
was absent from the tree and the check failed in the first merged run; with it the action announces the disabled state
the connection gives it.

## Windows gate

`docs/evidence/wave3-gate-windows.txt` records the run at this revision: `cargo fmt --all -- --check`, clippy for
`openscq30-lib` + `openscq30-desktop` + `openscq30-android` with `--all-targets -D warnings`, `cargo test` for
`openscq30-lib` + `openscq30-desktop` (desktop 409, lib 394, translations 21, entrypoint 6, profile_migration 10,
build_resources 2, device_art 1, windows_console 1, doc-tests 1 passed and 2 ignored; 0 failed), the 64-test Python
suite, `cargo test -p openscq30-cli --test device` (30 passed) and the desktop build. All commands exited 0. The debug
`openscl4.exe` the UI Automation runs drove has SHA-256
`6C5A2B69933286FDE2EBA71E1F2D185F0449AEFE5F08B782818E6D1484AD07D6` (118,313,984 bytes).

The gate host is Windows 11 Pro 10.0.26300 with one 2560x1440 display at 125 %, rustc/cargo 1.99.1 from
`rust-toolchain.toml`, Python 3.11.15 (64-bit), PowerShell 7.7.1, Prettier 3.9.10.

## UI Automation: English and Russian

Both pilot runs drove the ordinary `openscl4 --desktop-pilot` window of one process through the shared scenario
(`scripts/pilot-app-check.ps1 -EvidenceSet wave3`), on a fresh configuration, with the saved Liberty 4 Pro record and
the debug-only virtual opener; no Bluetooth and no physical device were involved. The release-window runs drove the
default start (the release window, not the pilot) with the debug-only `OPENSCQ30_DEMO`/`OPENSCQ30_PAGE` development
seams through `scripts/pilot-app-check.ps1 -ReleaseWindow -EvidenceSet wave3`. The pilot runs drove the
pilot path of the scenario as committed at `3a1ea923e`; `1262187e5` changes only the release-window scenario's focus
re-anchor, so the pilot path is byte-identical to the committed file's.'

| Run             | Checks | Passed | Failed | Keyboard-focus failures | Other failures | Screenshots |
| --------------- | ------ | ------ | ------ | ----------------------- | -------------- | ----------- |
| Pilot English   | 775    | 775    | 0      | 0                       | 0              | 83          |
| Pilot Russian   | 775    | 775    | 0      | 0                       | 0              | 83          |
| Release English | 53     | 53     | 0      | 0                       | 0              | 7           |
| Release Russian | 53     | 53     | 0      | 0                       | 0              | 7           |

The pilot runs are `docs/evidence/wave3-app-check-<language>-{checks,uia}.txt` with the `docs/images/wave3-*.png`
screenshots; the release runs are `docs/evidence/wave3-release-app-check-<language>-{checks,uia}.txt` with the
`docs/images/wave3-release-*.png` screenshots. The checks file lists only checks, the UIA file records the
accessibility trees and the app's session log lines, and neither carries a machine path, a worktree path or a
device address.

## What the merged runs cover

The wave-3 checks are visible in the merged run's check list next to the wave-0 to wave-2 checks; the scenarios keep
the two languages' wording throughout, so the same checks are named in each language's own words.

- **Content-scale layouts (#341).** Six runs seed the application content scale (100/110/125 %) and the theme
  (light/dark): at 100 and 110 % the appearance panel keeps two columns, its aside is the right column and its
  choices end before it; at 125 % the page folds into one column, the choices stay inside the window and the aside
  follows the main column below them. The 125 % runs also drive the Equalizer, Quick presets and Comfort pages, and
  reach the settings aside after scrolling the page, which the scenario records as its own step.
- **Breadcrumb (#343).** Six runs measure the device name, the chevron and the section name of the Controls page's
  heading at the three content scales in both themes and require one vertical centre line (one pixel between them);
  the Overview's heading draws no breadcrumb and its section name is absent from that page's tree.
- **Device cards (#342).** The My devices page is measured at the three content scales and themes, at 1280 x 820 and
  at the 800 x 700 minimum: every card keeps the scaled cell height, its Open/Connect action stays inside the card's
  own rectangle, the Add card's cell is scrolled into the tree at the minimum width and the last card row does not
  meet it; the 125 % run clicks the saved record's Connect action and checks the demo state is drawn.
- **Equalizer chart (#344).** The Equalizer page is checked at the content scales and with the wide chart: the drawn
  curve, the fill and the grid end on the outer bands with the measured inset on both sides, the band field row sits
  under its own band's column, and the band values follow the shared written curve; the screenshots show the chart's
  ends at 100/110/125 %.
- **Disabled states in the accessibility tree (#345).** The segmented theme choice and the connected home-screen
  action are announced enabled; after the active record is forgotten the Settings page's home-screen action is
  announced disabled and its activation fires nothing; the import preview's confirm action is announced enabled for a
  usable file, and the preview of an unusable file announces the blocked action disabled; the applied preset card's
  action is announced enabled before it is applied and disabled once the applied mark cannot run again.
- **Release-window keyboard chain (#346).** The release window's Settings page publishes the shared controls' state
  and Tab/Space (and Enter for the Toggle) reach the Theme, Content scale, accent Swatch, device-picture and Sound
  modes choices, the one-earbud badge Toggle, the app language Select, the notification-area Toggle and the tray item
  CheckRows; each choice lands in `openscl4-config.toml`. A second start on the Comfort device page reaches and acts
  on a settings-row Toggle. The run keeps the 125 % content-scale choice, which folds the page as #341 defines it.
- **One window, one process, one session.** The scenario keeps driving one window per phase, and the app's own session
  log (`<config>/logs/openscl4.log`) shows exactly one session opened at a time and the last one closed before the
  process left.

## Targeted headless checks of the criteria UIA cannot reach

The gate's test suites cover the criteria the UI Automation scenario cannot see: the three `responsive_layout` tests
read the arrangement from the element tree at 100/110/125 % and at the minimum width (#341); `page_heading` measures
the breadcrumb centres at the three scales and with a long device name (#343); the three `device_cards` tests cover
the empty state and the scaled rows, which the pilot's virtual entry never reaches (#342); the three disabled-state
`accessibility` tests read the announced state from the real components (#345); the release-window keyboard-chain test
covers the focus chain and the changed state behind each control (#346); and the equalizer tests hold the chart's
outer-band ends and the shared inset rule (#344).

## Supersession: per-ticket evidence and this merged set

- The per-ticket evidence stays with its tickets: `docs/evidence/341-*`, `342-*`, `343-*`, `344-*`, `345-*`,
  `346-*` and their `docs/images/<ticket>-*.png` screenshots were produced on each branch's own tree.
- #343's and #344's UI Automation evidence was captured before #341's content-scale breakpoints existed, so their
  125 % screenshots show the pre-#341 layout. They are **not** merged-tree evidence, and this document does not
  present them as such; the merged-tree evidence for those fixes is the `wave3-*` set produced above.
- #341's, #342's and #345's runs likewise predate the other wave-3 merges; the merged `wave3-*` set is the single run
  every wave-3 fix is checked against together.

## Limitations

- Virtual transport only: the UI Automation opener reproduces the Liberty 4 Pro responder, and the battery and
  charging probes report their typed `timeout` instead of an answer. Physical-device acceptance stays with the
  platform owners (#275/#277).
- The release-window runs start the release path with the debug-only `OPENSCQ30_DEMO`/`OPENSCQ30_PAGE` development
  seams; a release build ignores them. The scenario drives the release window's legacy controller path, not a
  physical connection.
- The runs drive English and Russian; the other thirteen languages are covered by the translation completeness test,
  not by the scenario.
- Linux and Android host checks are CI's; `docs/evidence/wave3-gate-windows.txt` is the Windows release-client gate.
- UI Automation reads rectangles and announced states; the screenshots were reviewed for clipping and overlap, but
  the runs do not prove hardware rendering on every display or DPI.
