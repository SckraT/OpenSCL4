# #320 Evidence: diagnostics page and the retired About panel

Historical screenshot paths and filename patterns refer to the [UIA archive](screenshots.md).

Product revision `f6d256c60` on `codex/320-diagnostics-page` (base `c10bea4f56da1664efafa490bc833af6a8812dd8`,
origin/master after #319, #333 and #322). All results below belong to the virtual A3954 transport unless a line says
otherwise; no physical device was used for this ticket. The three probes, their redaction, the manifest, the archive
and the prefilled issue URL are the core/session API from #333 (ADR-0005); this ticket consumes it from the window.

## Page, route and navigation

| Criterion                                                                  | Entry point                                                                      | Evidence                                                                                                                                                                                                                              |
| -------------------------------------------------------------------------- | -------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Page.diagnostics`, route, title, own page and device-page exclusion       | `desktop/ui/types.slint`, `app.slint`, `strings.slint`                           | headless element-tree test `the_diagnostics_surface_is_only_drawn_for_the_modular_window` (the page is drawn from the same window state only behind the flag); UIA “the diagnostics page names itself and starts at the device step”, “the diagnostics page shows no device error banner” |
| Sidebar item in the bottom group                                           | `desktop/ui/shell.slint`                                                         | same element-tree test (the entry is drawn only when `AppState.modular`); UIA “the Settings row opens the diagnostics page” and the page screenshots                                                                            |
| Compact “Open diagnostics” row in Settings instead of the old `AsidePanel` | `desktop/ui/pages/settings.slint`                                                | same element-tree test (the modular Settings page draws “Open diagnostics” and no second panel; the legacy one keeps “Copy logs”); UIA “the modular Settings page offers the diagnostics page”, “the modular Settings page has no second diagnostics panel with its own actions”; `docs/images/320-settings-{en,ru}.png` |
| About page diagnostics panel and handlers removed                          | `desktop/src/pilot/app_diagnostics.rs`, `app_wiring.rs`                          | UIA “the About page no longer carries the diagnostics panel”; headless `the_remaining_device_settings_pages_show_the_confirmed_rows` asserts the About page publishes no second panel; `docs/images/320-about-{en,ru}.png`            |
| Copy logs moved to the page                                                | `pages/diagnostics.slint` page heading                                           | UIA “the diagnostics page offers Copy logs”, “the Copy logs action confirms it copied the log entries”                                                                                                                                |
| No device-error banner on the page                                         | `app.slint` device-page exclusion                                                | the page is excluded from the device pages in `app.slint`, so no banner is part of it; UIA “the diagnostics page shows no device error banner”                                                                                        |
| Legacy path shows no page and no item                                      | `AppState.modular`, never set by `desktop/src/app/` or `view.rs`/`controller.rs` | element-tree tests draw the legacy window (`modular = false`) without the page, its sidebar entry or the Settings row, with its own `Copy logs` panel kept, and the unset flag defaults to the legacy value; the supplementary source test `the_legacy_release_path_never_selects_the_modular_surface` asserts the legacy backends never set it |

## Steps and actions

| Criterion                                        | Evidence                                                                                                                                                                                                                                                                                                                             |
| ------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| device → capture → review → done step flow       | UIA page phase in both languages; `docs/images/320-diagnostics-{device,capture,done}-{en,ru}.png`                                                                                                                                                                                                                                    |
| Device card and Start capture                    | UIA “the device card names the confirmed model”, “Start capture action can be focused with the keyboard”                                                                                                                                                                                                                             |
| Busy/progress “N of 3 probes”, frames, Cancel    | UIA “the capture step reports progress through the three fixed probes”, “the capture step offers Cancel”, “the archive carries the captured frames”; headless `the_diagnostics_page_runs_the_three_probes_and_saves_the_reviewed_archive` (progress from `CommandCompleted`) and `cancelling_the_capture_leaves_no_review_or_result` |
| Probe list with typed statuses and timeouts      | UIA “the two silent probes are reported as unanswered instead of invented data”, “the state probe is marked as a succeeded reading”, “the unanswered probes are marked as failed readings”; manifest statuses below                                                                                                                  |
| Archive size and contents                        | UIA done-step checks and the archive inspection below                                                                                                                                                                                                                                                                                |
| Optional note + warning not to enter identifiers | UIA “the review warns before the user writes identifiers into the note”, “the review note accepts the user text”, manifest note check                                                                                                                                                                                                |
| Redaction/privacy copy                           | UIA page text checks (`No serial number, Bluetooth address or peer name is written to the archive.`); `docs/images/320-diagnostics-device-{en,ru}.png`                                                                                                                                                                               |
| Back / Save ZIP / Open GitHub issue              | element-tree tests: Save ZIP is drawn on the capture-only review, Open GitHub issue only when a report exists; UIA invokes Save ZIP and the issue button; Back/Done return to the device step                                                                                        |
| Done step with archive name, issue and Done      | UIA done-step checks and screenshots `docs/images/320-diagnostics-done-{en,ru}.png`                                                                                                                                                                                                                                                  |
| Demo/unsupported honest status                   | headless element-tree test `the_demo_marker_is_drawn_only_for_the_demo_responder` (the “Simulated device data” tag is drawn for the virtual demo responder and not for a saved record); UIA “the saved record is not claimed as simulated on the diagnostics page” and the unanswered probe results; headless `the_demo_device_is_named_as_simulated_on_the_diagnostics_page` (the backend marks the virtual responder) |

## Backend contract

| Criterion                                                                                                | Evidence                                                                                                                                                                                                                                                                                                    |
| -------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Probes run through `run_diagnostics_in_generation` with progress from typed commands                     | headless `the_diagnostics_page_runs_the_three_probes_and_saves_the_reviewed_archive` (run, rows, frames, manifest); the run itself is exercised by `core/crates/session/tests/probe_diagnostics.rs`                                                                                                         |
| Generation/epoch guard, no mixed report                                                                  | #333 tests `a_generation_replaced_during_a_probe_run_returns_no_report`, `a_replaced_generation_never_starts_a_probe_run`; the page's own late-result guards are unit-tested (`a_late_run_or_save_never_changes_the_page_after_cancel`) and the `Unidentified` branch is covered by `an_unidentified_device_offers_the_capture_without_probes`. The page clears rows and shows the typed cause instead of a report; no desktop apply-path test claims the generation branch. |
| `Set_note` before `export_diagnostics_report`                                                            | headless test writes “left earbud pops” through `diagnostic-note` and asserts it in the manifest; the note never enters the issue URL (UIA issue check)                                                                                                                                                     |
| `Unidentified` → honest “diagnostics unavailable” + capture export                                       | the page enables the session's opt-in capture when the user opens the page and keeps it through the `Unidentified` review, so the capture-only export carries the exchange the connection produced; the review says the archive “may contain no frames” and draws no issue button. Headless `an_unidentified_device_offers_the_capture_without_probes`: the review shows the typed failure and no report, the first save fails without losing the capture, the retry writes a capture manifest with `probeCount` 0, a null model and `frameCount` > 0; `core/crates/session/tests/probe_diagnostics.rs::an_unidentified_device_refuses_the_run_without_claiming_reads_are_available` |
| Save through the native save-dialog seam on a blocking task, result tied to the selection token          | `desktop/src/pilot/app_diagnostics.rs` (`spawn_blocking` chooser, `DiagnosticsSaved` selection check); headless `a_save_of_a_replaced_selection_never_changes_the_new_page`                                                                                                                                 |
| Prefilled issue URL from `DiagnosticSession::issue_url`, opened only by its button, no ids, no auto-send | the button is drawn only when a report exists (element-tree tests), so a capture-only archive has no prefilled issue. UIA records the URL through the debug seam and asserts model + `state` present; the control address, the saved device name, the virtual identity serial and the note are absent; no browser is opened by the scenario; only `diagnostic-open-issue` calls the opener. Serial masking in captured frames is asserted by the headless A3027 probe test (its state frame carries the synthetic `3027TEST00000000` serial). |
| No device writes                                                                                         | headless test asserts every outbound frame of the probe device has the read bit set; #333 asserts the probe catalog is exactly three read-only commands; UIA “the diagnostics run left the confirmed device state unchanged”                                                                                |

## Archive inspected by the UI Automation run

Both languages produced the same report (the run's archive is removed after the checks):

```json
{
  "schema": 2,
  "model": "A3954",
  "note": "uia note",
  "probeCount": 3,
  "probes": [
    { "id": "state", "status": "ok", "elapsedMs": ... },
    { "id": "battery", "status": "timeout", "elapsedMs": ... },
    { "id": "charging", "status": "timeout", "elapsedMs": ... }
  ],
  "frameCount": > 0,
  "redaction": { "serials": true, "addresses": true, "unreviewedResponses": true }
}
```

The archive's `frames.jsonl` is non-empty and the ZIP is 3152 bytes (both languages; the scenario logs the measured size).
Neither the archive nor the recorded issue URL contains the control address `00:00:00:00:00:01`, the saved device
name, the virtual responder's identity serial `A3954DEMO0000000` or the note. The state-frame serial masking itself is
asserted where a state body with a synthetic serial is captured: the headless A3027 probe test excludes
`3027TEST00000000` and its hexadecimal form from the archive.

## Tests added

- `desktop/src/pilot/app_wiring.rs` tests: `the_diagnostics_page_runs_the_three_probes_and_saves_the_reviewed_archive`,
  `an_unidentified_device_offers_the_capture_without_probes` (page-entry capture, failed first export, retry with
  `frameCount` > 0), `cancelling_the_capture_leaves_no_review_or_result`,
  `a_save_of_a_replaced_selection_never_changes_the_new_page`,
  `the_diagnostics_surface_is_only_drawn_for_the_modular_window` (element tree; page, sidebar entry and Settings row
  drawn only with `AppState.modular`, legacy Settings panel kept),
  `the_capture_only_review_offers_no_issue_and_no_probe_results` (element tree; Save ZIP without report, issue only
  with a report, capture-only archive sentence), `the_diagnostics_page_explains_an_empty_state_instead_of_offering_a_run`
  (element tree), `the_demo_marker_is_drawn_only_for_the_demo_responder` (element tree),
  `the_demo_device_is_named_as_simulated_on_the_diagnostics_page` (backend flag), and
  `the_legacy_release_path_never_selects_the_modular_surface` (supplementary source check for the legacy backends).
- `desktop/src/pilot/app_diagnostics.rs` unit tests: `a_late_run_or_save_never_changes_the_page_after_cancel`
  (late completion guards) and `the_prefilled_issue_exists_only_after_a_report`.
- `desktop/tests/translations.rs` covers the ~34 new static strings in all fifteen language documents (21 tests pass).
- The shared UI Automation scenario gained the diagnostics phase with the saved-record-not-simulated and
  identifier checks; the About-page export phase was removed.

## Gate

The Windows gate and its command output are in `docs/evidence/320-gate-windows.txt`; it ran on the product tree
`f6d256c60` and covers `cargo fmt --all --check`, clippy for `openscq30-lib`, `openscq30-desktop` and
`openscq30-android` with `-D warnings`, `cargo test -p openscq30-lib -p openscq30-desktop` (desktop 397, lib 394,
translations 21), the 64-test Python suite, `cargo test -p openscq30-cli --test device` (30 passed) and the desktop
build. UI Automation: EN 482 checks and RU 482 checks, 0 failures in each language (keyboard-focus 0, other 0); the
diagnostics archive was 3152 bytes in both runs.

## Limitations

- Virtual transport only (the UIA opener reproduces the Liberty 4 Pro responder); physical-device acceptance stays with
  the platform owners (#275/#277). The battery and charging probes time out on that responder and the evidence records
  that typed result rather than simulating an answer.
- The UI Automation diagnostics phase runs on the saved Liberty 4 Pro record, not on the virtual demo entry, so the
  “Simulated device data” marker is asserted headlessly (element-tree test) and the UIA run asserts the saved record is
  not claimed as simulated. The capture-only archive of an unidentified device is covered headlessly: the UIA opener
  always answers with an identified model.
- English and Russian were driven through UIA; the other thirteen languages are covered by the translation
  completeness test, not by the scenario.
- Linux and Android host checks remain CI's; this evidence is the Windows release-client gate.
