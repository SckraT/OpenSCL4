# #334 wave 2 integration: merged-tree acceptance

Historical screenshot paths and filename patterns refer to the [UIA archive](screenshots.md).

The verified revision is `ce2d4af40c5c8daf2337ee2c33d534364549b9f8`, the `master` tree after the five wave-2 pull
requests: #319 (`54827a3b6`, PR #337) → #333 (`7c353b812`, PR #335) → #322 (`c10bea4f5`, PR #336) → #320
(`90a889d70`, PR #338) → #323 (`ce2d4af40`, PR #339). The branch `codex/334-wave2-acceptance` adds this evidence only;
no product or test file differs from that revision, and no product defect was found that needed a fix. All results
belong to the virtual transport unless a line says otherwise; no physical device is part of this ticket.

## Merged tree and its integrity

| Change                                                  | Merge commit | Pull request | Product area in this tree                                                                                      |
| ------------------------------------------------------- | ------------ | ------------ | -------------------------------------------------------------------------------------------------------------- |
| #319 backend messages instead of strings                | `54827a3b6`  | #337         | both backends publish `UiMessage`, model catalog, RU translations, catalog-completeness rules                  |
| #333 read-only diagnostics probes and the report export | `7c353b812`  | #335         | `core/crates/diagnostics`, `SessionHandle::run_diagnostics_in_generation`, manifest/ZIP/issue URL              |
| #322 overview grids and home-screen editor              | `c10bea4f5`  | #336         | measured page width and content scale choose the column count; the editor lists the supported blocks           |
| #320 diagnostics page and the retired About panel       | `90a889d70`  | #338         | `Page.diagnostics`, route, sidebar item, Settings row, three probes, review/archive/issue, About panel removed |
| #323 UI-kit contract documents and agent skill          | `ce2d4af40`  | #339         | `desktop/ui/UI_KIT.md`, `GUIDE.md`, `SOURCE.md`, `.agents/skills/use-openscl4-ui-kit/SKILL.md`                 |

- Every merge commit above is an ancestor of the verified revision (`git merge-base --is-ancestor <commit> HEAD` is
  true for all five).
- The core diagnostics API is unchanged after its merge: `git diff 7c353b812..ce2d4af40 -- core/ transports/` is empty,
  so `docs/evidence/333-gate-windows.txt` and `docs/evidence/333-probes.md` keep describing the code in this tree.
- The product tree of #320 is the one its own gate recorded: `git diff f6d256c60..90a889d70` changes the #320 evidence
  files only, and `git diff 90a889d70..ce2d4af40 -- desktop/ lib/ android/ core/ cli/ transports/` changes documentation
  under `desktop/ui/` only. `#323` adds the contract documents, not product code.
- The shared UIA scenario is unchanged after the #320 merge:
  `git diff 90a889d70..ce2d4af40 -- scripts/pilot-app-check.ps1` is empty, so the run below is the same scenario the
  #320 evidence was produced with.

## Windows gate

`docs/evidence/wave2-gate-windows.txt` records the run at this revision: `cargo fmt --all -- --check`, clippy for
`openscq30-lib` + `openscq30-desktop` + `openscq30-android` with `--all-targets -D warnings`, `cargo test` for
`openscq30-lib` + `openscq30-desktop` (desktop 397, lib 394, translations 21, entrypoint 6, build_resources 2,
device_art 1, windows_console 1, profile_migration 10, doc-tests 1 passed and 2 ignored; 0 failed), the 64-test Python
suite, `cargo test -p openscq30-cli --test device` (30 passed) and the desktop build. All commands exited 0. The debug
`openscl4.exe` the UIA runs drove has SHA-256
`46C78CDFCCF9387DBCB16E01F3849105C6A6C82ED413293419A4FBB826435DC8` (118,297,088 bytes).

The gate host is Windows 11 Pro 10.0.26300 with one 2048x1152 display at 125 %, rustc/cargo 1.99.1 from
`rust-toolchain.toml`, Python 3.11.15 (64-bit), PowerShell 7.7.1.

## UI Automation: English and Russian

Both runs drove the ordinary `openscl4 --desktop-pilot` window of one process through the shared scenario
(`scripts/pilot-app-check.ps1 -EvidenceSet wave2`), on a fresh configuration, with the saved Liberty 4 Pro record and
the debug-only virtual opener; no Bluetooth and no physical device were involved. The window was resized to
1280x820 logical (1616x1065 physical) at the system's 125 % DPI.

| Language | Checks | Passed | Failed | Keyboard-focus failures | Other failures | Screenshots |
| -------- | ------ | ------ | ------ | ----------------------- | -------------- | ----------- |
| English  | 482    | 482    | 0      | 0                       | 0              | 50          |
| Russian  | 482    | 482    | 0      | 0                       | 0              | 50          |

The runs are `docs/evidence/wave2-app-check-<language>-{checks,uia}.txt`; the screenshots are
`docs/images/wave2-*.png`. The checks file lists only checks, the UIA file records the accessibility trees and the app's
session log lines.

### Diagnostics page (EN and RU)

- The modular Settings page offers one compact “Open diagnostics” row and no second diagnostics panel; the row opens
  the page, which names itself and starts at the device step, shows the confirmed model (A3954 / Liberty 4 Pro), says
  that nothing is sent automatically and that the archive stays on this computer, and shows the “Simulated device
  data” marker only for the demo responder, not for the saved record the run uses.
- Start capture runs the three read-only probes with live “N of 3 probes” progress and Cancel. The review lists the
  three probes of the fixed catalog: the state probe is a succeeded reading and the two silent probes are reported as
  unanswered (typed `timeout`) instead of invented values; the page shows no device-error banner.
- The review warns before the user writes identifiers into the note, the note field announces its accessible label and
  accepts the scenario's note; the archive it saves (3152 bytes in both languages) contains `manifest.json`,
  `frames.jsonl` and `README.txt`. The manifest is the typed report: `schema` 2, `model` `A3954`, `probeCount` 3,
  statuses `ok`/`timeout`/`timeout`, the review note, `frameCount` > 0 and the redaction flags `serials`, `addresses`
  and `unreviewedResponses`.
- The archive carries no control address (`00:00:00:00:00:01`), no saved-device name and no serial-shaped identifier;
  the prefilled GitHub issue is opened only by its button, its URL names the model and probe statuses only and carries
  no control address, device name, serial number or user note; no browser or network request happens otherwise.
- Copy logs moved from the Settings panel to the page and confirms the copy; Done returns to the device step and the
  page starts over. The confirmed device state is unchanged after the run, so the probes wrote nothing.
- The About device page no longer carries the old diagnostics panel or its export/capture rows.
- The page controls the run through the session's own typed diagnostics API: the generation/selection guards, the
  late-result guards and the capture-only review are covered headlessly by the tests listed below.

### Messages from the backend (#319)

The Russian run drives the same states through the translated window instead of English fallback: the Add dialog's
typed discovery failure shows the model's translated catalog message, the mode labels above the scale and the model
pages use the localized option/name catalog, and the connection/close/banner phrases come from the catalog. The check
that asserts the translated failure text fails on an untranslated model phrase by construction. `tests/translations.rs`
(the 21 desktop tests in the gate) enforces the catalog rules: every static string is translated in every language,
model-sourced catalog strings require Russian, every model message key has a catalog branch with a non-empty source,
and no unused translation remains.

### Overview grids, hero and editor (#321/#322)

At application content scales 100 %, 110 % and 125 % (seeded in the saved settings, not the system DPI) the scenario
measured and checked:

- the shortcut grid takes its column count from the measured page width and scale — 4 cards per row at 100 % and
  110 %, 3,1 at 125 %; the quick-toggle grid 4,2, 4,2 and 3,3 cells per row respectively;
- the shortcut cards keep their scaled minimum, the quick-toggle cells their bounded width (209,6 px at 125 % against
  the 215,0 px bound) and their compact scaled height; a long label is elided inside the bounded cell instead of
  widening the strip;
- the hero is a landmark named after the device, a single identity and battery row with no toggle cell, and the quick
  toggles are their own panel under it with a compact gap;
- no Overview element is clipped horizontally at any scale (largest right edge 887/885/890 against the 929 px page at
  100/110/125 % with the scenario's own window width; the hero phase measured 1267/1264/1260 against 1309 px on its
  wider window);
- the seeded `overviewLayout`/`quickToggles` document keeps its format and order; the layout editor opened from the
  Overview lists the seven blocks this backend fills, leaves the unfilled blocks out, moves its row 4 between the saved
  positions of the listed blocks, keeps the unfilled blocks' saved positions, saves the moved order and closes with
  Done. `choosing_a_quick_toggle_saves_the_storage_format_both_cores_read` and
  `the_layout_editor_changes_the_card_it_lists` cover the storage and editor behavior headlessly.

### Regression surfaces: quick toggles, profiles, presets, tray, legacy window

- Quick toggles: the Overview publishes the confirmed quick toggles and a chosen toggle keeps the storage format both
  cores read; the hero/panel checks above are the UIA part.
- Equalizer profiles: the library phase imports two profiles through the seam, confirms the import preview and its
  typed note, applies one profile and reads the confirmed curve, applies the second, exports the library and reads the
  written file back (both profiles and their gains); the applied mark and the confirmed curve are asserted.
- Quick presets: the library phase creates a preset from the confirmed settings, changes the sound mode and the curve,
  applies the preset from its card, and checks the confirmed mode, the confirmed curve and the applied marks.
- Tray: with the notification-area icon on, closing hides the window, the process stays, a second start restores the
  hidden window, and the session log still shows one opened session and no second one; the tray phase ends the process
  itself because the tray menu is not reachable through UI Automation.
- Legacy release path: the Headless tests below keep the legacy window and its diagnostics panel, and none of the
  wave-2 surfaces leaks into it.

### No identifiers and no machine paths in the evidence

- Both UIA logs and both checks files contain no absolute path, no worktree/config/temp path, no Bluetooth address and
  no serial number (scans for `D:\`, `C:\Users`, the worktree name, the synthetic control address
  `00:00:00:00:00:01` and the synthetic serials `A3954DEMO0000000`/`3027TEST00000000` return no match). The scenario
  writes the archive and the issue URL to file names only.
- The archive and issue URL are checked by the scenario for the control address, saved-device name, serial and note;
  the diagnostics page itself shows only the model, firmware and the collected-frames explanation.
- The screenshots were inspected by eye for this ticket: diagnostics device/capture/done, Settings with the compact
  diagnostics row and no old panel, About without the diagnostics panel, Overview grids and layout editor at all three
  scales, the device catalog and its translated failure dialog, the sound-mode tiles, the equalizer/profile/preset
  pages and the restored tray window. No address, serial or machine path appears in them.

## Check-set union and supersession

The merged run must carry the union of the checks the wave-2 revisions defined. `#321` (hero/panel), `#319` (backend
messages), `#322` (grids/editor) and `#320` (diagnostics page) each recorded their own set on their own branch:

| Set    | Checks per language | Relation to the merged run                                                                                                                           |
| ------ | ------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| #319   | 349                 | all checks present except the 11 About-panel diagnostics-export checks #320 retired; measured layout values updated                                  |
| #320   | 482                 | the merged run is this set exactly: 0 checks missing after normalising run-specific measured values                                                  |
| #322   | 445                 | all checks present except the same 11 About-panel checks and 4 catalog-scenario checks renamed by #319's final wording; measured layout values match |
| merged | 482 EN, 482 RU      | 0 failures; every branch check that is not run is one of the superseded names above                                                                  |

- The 11 retired names are the opt-in capture/export phase of the About page (“the About page shows the opt-in capture
  toggle”, its export rows and result, the archive/manifest checks of that old phase). #320's acceptance criterion is to
  remove that panel after connecting the diagnostics page: the merged run replaces the old phase with the 45
  diagnostics-page/Settings/About checks listed above, including the stronger identifier-free archive and issue URL
  checks, and the About page check that the panel is gone. This is a required replacement, not a removal of coverage:
  the retired phase exported the same archive from a panel the ticket requires to be deleted.
- The 4 renamed catalog checks are the #322 wording of the Add-dialog scenario. The merged scenario drives both cases
  the #319 final set drives: a cancelled discovery of `Life Q35` and a refused discovery of `Q11i`, whose translated
  catalog message is asserted, plus the checks that neither dialog wrote a record and kept the added card. The 7
  merged checks cover what the 4 #322 names covered.
- No check was deleted or weakened without a replacement, and the measured bounds in the merged run equal the final
  #320/#322 values (for example the 125 % quick-toggle strip is 96,0 px against the 125,0 px bound; an earlier 96,8 px
  measurement belongs to the pre-#322 layout that this tree no longer has).

## Targeted headless checks

These ran separately at this revision (`cargo test -p openscq30-desktop --lib <name> -- --exact`), each with exit 0 and
`1 passed`:

- `pilot::app_wiring::tests::the_diagnostics_surface_is_only_drawn_for_the_modular_window` — the page, its sidebar
  entry and the Settings row are drawn only with the modular flag; the legacy window keeps its own `Copy logs` panel
  and draws no diagnostics page even when the route is selected.
- `pilot::app_wiring::tests::the_legacy_release_path_never_selects_the_modular_surface` — the legacy backends never set
  the modular flag.
- `pilot::app_wiring::tests::the_diagnostics_page_runs_the_three_probes_and_saves_the_reviewed_archive` — the page run,
  probe rows, frame capture, note and manifest end to end. The session assertions include that every outbound frame of
  the probe path has the read bit set, so the page writes nothing.
- `pilot::app_wiring::tests::cancelling_the_capture_leaves_no_review_or_result`,
  `pilot::app_wiring::tests::the_capture_only_review_offers_no_issue_and_no_probe_results`,
  `pilot::app_wiring::tests::a_save_of_a_replaced_selection_never_changes_the_new_page`,
  `pilot::app_wiring::tests::the_demo_marker_is_drawn_only_for_the_demo_responder`,
  `pilot::app_wiring::tests::the_demo_device_is_named_as_simulated_on_the_diagnostics_page`,
  `pilot::app_wiring::tests::the_diagnostics_page_explains_an_empty_state_instead_of_offering_a_run`,
  `pilot::app_wiring::tests::an_unidentified_device_offers_the_capture_without_probes`,
  `pilot::app_diagnostics::tests::a_late_run_or_save_never_changes_the_page_after_cancel`,
  `pilot::app_diagnostics::tests::the_prefilled_issue_exists_only_after_a_report` — selection/generation guards, the
  capture-only and unidentified reviews, the demo marker and the issue-only-with-report rule.
- `app::tests::the_legacy_window_state_carries_messages`,
  `app::tests::the_legacy_failure_and_banner_messages_are_catalog_keys` — the legacy window publishes catalog messages
  too (#319).
- `pilot::app_wiring::tests::the_layout_editor_changes_the_card_it_lists`,
  `pilot::app_wiring::tests::choosing_a_quick_toggle_saves_the_storage_format_both_cores_read` — the #322 editor and
  storage format.
- `pilot::app_wiring::tests::the_remaining_device_settings_pages_show_the_confirmed_rows` — the device settings pages,
  including the About page, publish the confirmed rows and no old diagnostics panel.

## Defects and limitations

- No reproducible product defect was found on this revision: the gate, the targeted tests and both UIA runs are green,
  and no TDD fix/regression was needed in this branch. The branch is evidence-only.
- Virtual transport only: the UIA opener reproduces the Liberty 4 Pro responder, and the battery and charging probes
  report their typed `timeout` rather than an invented answer. Physical-device acceptance stays with the platform
  owners (#275/#277); `docs/evidence/304-appwindow-coverage.md` records which criteria are UIA, virtual-transport or
  owner-only.
- Linux and Android host checks are CI's; this evidence is the Windows release-client gate.
- The UIA scenario drives English and Russian; the other thirteen languages are covered by the translation completeness
  test, not by the scenario. The UIA opener always answers with an identified model, so the capture-only archive of an
  unidentified device is covered headlessly.
- Content scales 100 %, 110 % and 125 % are the supported set; 150 % is out of scope by the port specification.

## Reproduce

```powershell
cargo fmt --all -- --check
cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android --all-targets -- -D warnings
cargo test --locked -p openscq30-lib -p openscq30-desktop
python -m unittest discover -s scripts/tests -v
cargo test --locked -p openscq30-cli --test device
cargo build --locked -p openscq30-desktop --bin openscl4

pwsh scripts/pilot-app-check.ps1 -Language en -EvidenceSet wave2 -ExePath <target>/debug/openscl4.exe -OutDir <out-en>
pwsh scripts/pilot-app-check.ps1 -Language ru -EvidenceSet wave2 -ExePath <target>/debug/openscl4.exe -OutDir <out-ru>
```
