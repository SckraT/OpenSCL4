# Wave 4 integration: merged-tree acceptance

Historical screenshot paths and filename patterns refer to the [UIA archive](screenshots.md).

The verified revision is `f5176bb10874e0e1c1e634516f1ad8538efd779b` (branch `codex/wave4-integration`), the merged tree
of the three wave-4 pull requests on base `d7f9eb8e4678f243882412131ed7e72c27e59c11` (`origin/master`, the wave-3
merge, PR #353). The evidence commit adds the files this document and the UI Automation runs name; no product or test
file differs from that revision. The branch was merged locally in this worktree; no pull-request branch and no
`master` was changed, and nothing was merged or closed upstream.

All results belong to the virtual transport unless a line says otherwise; no physical device is part of this
integration.

## Merged tree and its integrity

| Change                                                       | Branch tip  | Merge commit | Ticket | Product area in this tree                                                                                                                              |
| ------------------------------------------------------------ | ----------- | ------------ | ------ | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| sidebar SOUND/DEVICE parity between the two window entries   | `333198119` | `e151b49d7`  | #358   | `desktop/src/view.rs` (`sound_section`/`device_section`), pilot publication in `pilot/app_settings.rs`/`app_wiring.rs`/`app_modes.rs`, parity tests, UI kit |
| segmented focus ring sized by the focused option             | `de7c0fc2a` | `28330366b`  | #354   | `desktop/ui/components/settings.slint`, `accessibility::segmented_focus_ring` test, shared scenario modes, UI_KIT/GUIDE                                    |
| section pages take their content height; Sound mode aside    | `3793316b9` | `f5176bb10`  | #355   | `desktop/ui/pages/sections.slint` (nested `ScrollArea` removed), `desktop/src/section_page_layout.rs`, `desktop/src/lib.rs`, UI_KIT/GUIDE                   |

- Every branch tip above is an ancestor of `f5176bb10`; the merge order is #358 → #354 → #355.
- The only file that conflicted during the three merges is `scripts/pilot-app-check.ps1`; the integration changed no
  other file while merging, and the merge commits add nothing beyond the branch tips' own commits.
- The merged pilot run executes 828 checks per language: the wave-3 775 plus the wave-4 deltas — 48 from #355, 5 from
  #358 and none from #354 in the pilot scenario. The release-window scenario executes 155 (the wave-3 53 plus 90 from
  #354, 6 from #355 and 6 from #358) and the pilot's own Settings pass 24 (#354). Both numbers are exactly the union of
  the branches' checks, so no branch's check was dropped.

## Conflict resolutions

Only `scripts/pilot-app-check.ps1` conflicted; the three branches extended the same scenario.

### `scripts/pilot-app-check.ps1`

#355 adds the `10k` phase (the Sound mode aside in the six seeded content-scale/theme runs), the same aside read in the
release window's third start and the aside geometry in the pilot's content-scale phase; #354 and #358, already merged
when #355 arrived, add the `-PilotSettings` mode, the segmented-ring helpers and checks and the SOUND/DEVICE parity
phase. The merge keeps every phase in order — the comment header runs `10a`–`10k`, the release window keeps its third
start, and the pilot run keeps its content-scale, ring and parity checks. The `finally` block's cleanup array stays one
`foreach` list and gains `releaseSoundProcess` beside the already-present `ringProcess`, so a phase that fails midway
still ends its own process and no other pilot's. The resolved file parses with zero errors (`Parser::ParseFile` over
the whole script) and neither phases nor check statements were removed; one line of the merge joined a closing brace to
the last check of `Invoke-PilotSettingsRingScenario`, which the integration restored before staging, so the merged file
keeps the function's shape. The commit is the merge commit `f5176bb10` itself.

### `desktop/ui/UI_KIT.md` and `desktop/ui/GUIDE.md`

Both branches edited the contract documents: #354 adds the focus-ring rule and its test expectation, #355 rewrites the
overflow row (the window's `ScrollArea` owns the page overflow; a page, its panels and its aside take their content
height) and adds the nested-`ScrollArea` rule. The text merge keeps both edits; nothing was dropped and the documents
stay Prettier-clean.

## Windows gate

`docs/evidence/wave4-gate-windows.txt` records the run at this revision: `cargo fmt --all --check`, Clippy for
`openscq30-lib` + `openscq30-desktop` + `openscq30-android` with `--all-targets -D warnings`, `cargo test` for
`openscq30-lib` + `openscq30-desktop` (desktop 417, lib 394, translations 21, entrypoint 6, profile_migration 10,
build_resources 2, device_art 1, windows_console 1, doc-tests 1 passed and 2 ignored; 0 failed), the 64-test Python
suite and the desktop build. All commands exited 0. The debug `openscl4.exe` the UI Automation runs drove has SHA-256
`5C24BBAAE40206DB4A76606BA128B65F3BACA796A81EA73458DD5C0829DAE07E` (118,141,952 bytes).

The gate host is Windows 11 Pro 10.0.26300 with one 2560×1440 display at 125 %, rustc/cargo 1.99.1 from
`rust-toolchain.toml`, Python 3.11.15 (64-bit) and PowerShell 7.7.1.

## UI Automation: English and Russian

The pilot runs drove the ordinary `openscl4 --desktop-pilot` window of one process through the shared scenario
(`scripts/pilot-app-check.ps1 -EvidenceSet wave4`), on a fresh configuration, with the saved Liberty 4 Pro record and
the debug-only virtual opener; no Bluetooth and no physical device were involved. The release-window runs drove the
default start (the release window, not the pilot) with the debug-only `OPENSCQ30_DEMO`/`OPENSCQ30_PAGE` development
seams through the same script with `-ReleaseWindow`. The pilot's own Settings pass ran with `-PilotSettings` on a fresh
configuration without a device session, because the appearance settings need none; its scenario writes the pilot log
names, so the committed copies take a `pilot-settings` segment (`wave4-pilot-settings-app-check-<language>-{checks,uia}.txt`)
while the ring screenshots keep the set's `wave4-settings-ring-*` names.

| Run                    | Checks | Passed | Failed | Keyboard-focus failures | Other failures | Screenshots |
| ---------------------- | ------ | ------ | ------ | ----------------------- | -------------- | ----------- |
| Pilot English          | 828    | 828    | 0      | 0                       | 0              | 96          |
| Pilot Russian          | 828    | 828    | 0      | 0                       | 0              | 96          |
| Release English        | 155    | 155    | 0      | 0                       | 0              | 17          |
| Release Russian        | 155    | 155    | 0      | 0                       | 0              | 17          |
| Pilot Settings English | 24     | 24     | 0      | 0                       | 0              | 3           |
| Pilot Settings Russian | 24     | 24     | 0      | 0                       | 0              | 3           |

The pilot runs are `docs/evidence/wave4-app-check-<language>-{checks,uia}.txt` with the `docs/images/wave4-*.png`
screenshots, the release runs are `docs/evidence/wave4-release-app-check-<language>-{checks,uia}.txt` with the
`docs/images/wave4-release-*.png` screenshots, and the pilot Settings pass is
`docs/evidence/wave4-pilot-settings-app-check-<language>-{checks,uia}.txt` with the three
`wave4-settings-ring-{theme,scale,device-color}-<language>.png` screenshots. The checks file lists only checks, the UIA
file records the accessibility trees and the app's session log lines, and neither carries a machine path, a worktree
path, a MAC address or a device address.

## What the merged runs cover

The wave-4 checks are visible in the merged run's check list next to the wave-0 to wave-3 checks; the scenarios keep
the two languages' wording throughout, so the same checks are named in each language's own words.

- **One sidebar rule for both entries (#358).** The pilot and the release window read the same SOUND and DEVICE group
  order from the accessibility tree, and both open **Sound and effects** and **Quick presets** from the sidebar; the
  pilot's `SOUND` now lists Sound mode, Equalizer, Sound and effects and Quick presets exactly as the release window
  does, and the Overview's "All presets" shortcut stays an additional path to the same page.
- **Segmented focus ring (#354).** The release window's Theme, Content scale and Device color choices are read at
  100/110/125 % content scale in both themes: each choice publishes one group and separate option rectangles inside it,
  the focused option's rectangle stays one option inside the group, and Tab moves the ring from option to option, with
  one screenshot per scale and theme. The pilot's own Settings page repeats the same geometry and proves Space and
  Enter still choose each option and save the configuration.
- **Section pages and the Sound mode aside (#355).** Six seeded pilot runs (100/110/125 % × light/dark) read the
  Sound mode aside: its title, explanation and three tips are drawn, every line is inside the window, the card is the
  right column while the page keeps two columns and follows the main column after the 125 % fold, and the card's last
  line is on screen. The release window's third start reads the same shared page and its minimum window, and the
  aside's scroll is the window's own (`SectionPage` no longer nests a `ScrollArea`).
- **One window, one process, one session.** The scenario keeps driving one window per phase, and the app's own session
  log (`<config>/logs/openscl4.log`) shows exactly one session opened at a time and the last one closed before the
  process left.

## Targeted headless checks of the criteria UIA cannot reach

The gate's test suites cover the criteria the UI Automation scenario cannot see: the four `section_page_layout` tests
hold the aside card inside its column at every content scale in both arrangements and the window's own scroll at the
minimum size (#355); `accessibility::segmented_focus_ring` pins the drawn ring to the focused option's rectangle
(#354); and the `view`/`app_wiring` parity tests hold the one SOUND/DEVICE rule for the pilot and the release window,
including the one-earbud Equalizer page (#358).

## #356: scroll-card gap measured on the merged tree

`docs/evidence/wave4-356-scrollbar-gap.md` records the measurement: after #355 removed the section pages' nested
`ScrollArea`, the page scrollbar sits in the window's own gutter on the device section pages as it does on the sound
pages. At the preferred 1280×820 window the only bar is at the same gutter column (1597 physical px) on every page and
the card→bar gap is 34/37/42 physical px (27.2/29.6/33.6 logical px) at 100/110/125 % — identical on Controls, Comfort,
Connections, Sound mode and Equalizer wherever the page scrolls — and at the 800×700 minimum window the same rule gives
24/26/30 physical px (19.2/20.8/24.0 logical px) from the same bar column (997). A page whose content fits draws no bar
at all; no page draws a second bar beside its cards. On the pre-#355 branch the device pages drew their own bar 1
physical px from the card while the sound page kept 33 px (`docs/images/358-controls-en.png`,
`docs/images/358-equalizer-en.png`). The measurement changes no product or test file; the ticket's own fix is left for
its branch.

## Supersession: per-ticket evidence and this merged set

- The per-ticket evidence stays with its tickets: `docs/evidence/354-*`, `355-*`, `358-*` and their
  `docs/images/<ticket>-*.png` screenshots were produced on each branch's own tree.
- #354's and #358's runs predate the #355 section-page change (and #355's runs predate the other two merges); the
  per-ticket screenshots show the branch's own layout. They are **not** merged-tree evidence, and this document does
  not present them as such; the merged-tree evidence for those fixes is the `wave4-*` set produced above.
- The #356 measurement in `docs/evidence/wave4-356-scrollbar-gap.md` belongs to this merged tree only: it measures the
  layout #355 produced and is not a fix for the ticket.

## Limitations

- Virtual transport only: the UI Automation opener reproduces the Liberty 4 Pro responder, and the battery and
  charging probes report their typed `timeout` instead of an answer. Physical-device acceptance stays with the
  platform owners (#275/#277).
- The release-window runs start the release path with the debug-only `OPENSCQ30_DEMO`/`OPENSCQ30_PAGE` development
  seams; a release build ignores them. The scenario drives the release window's legacy controller path, not a
  physical connection.
- The runs drive English and Russian; the other thirteen languages are covered by the translation completeness test,
  not by the scenario.
- Linux and Android host checks are CI's; `docs/evidence/wave4-gate-windows.txt` is the Windows release-client gate.
- UI Automation reads rectangles and announced states; the screenshots were reviewed for clipping and overlap, but
  the runs do not prove hardware rendering on every display or DPI.



