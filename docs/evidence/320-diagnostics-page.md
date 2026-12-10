# #320 Evidence: diagnostics page and the retired About panel

Product revision `fe5d0dc30` on `codex/320-diagnostics-page` (base `c10bea4f56da1664efafa490bc833af6a8812dd8`,
origin/master after #319, #333 and #322). All results below belong to the virtual A3954 transport unless a line says
otherwise; no physical device was used for this ticket. The three probes, their redaction, the manifest, the archive
and the prefilled issue URL are the core/session API from #333 (ADR-0005); this ticket consumes it from the window.

## Page, route and navigation

| Criterion                                                                  | Entry point                                                                      | Evidence                                                                                                                                                                                                                              |
| -------------------------------------------------------------------------- | -------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Page.diagnostics`, route, title, own page and device-page exclusion       | `desktop/ui/types.slint`, `app.slint`, `strings.slint`                           | source guard `pilot::app_wiring::tests::the_diagnostics_page_and_its_entry_are_gated_by_the_modular_flag`; UIA “the diagnostics page names itself and starts at the device step”, “the diagnostics page shows no device error banner” |
| Sidebar item in the bottom group                                           | `desktop/ui/shell.slint`                                                         | same guard test (item is drawn only when `AppState.modular`); UIA “the Settings row opens the diagnostics page” and the page screenshots                                                                                              |
| Compact “Open diagnostics” row in Settings instead of the old `AsidePanel` | `desktop/ui/pages/settings.slint`                                                | UIA “the modular Settings page offers the diagnostics page”, “the modular Settings page has no second diagnostics panel with its own actions”; `docs/images/320-settings-{en,ru}.png`                                                 |
| About page diagnostics panel and handlers removed                          | `desktop/src/pilot/app_diagnostics.rs`, `app_wiring.rs`                          | UIA “the About page no longer carries the diagnostics panel”; headless `the_remaining_device_settings_pages_show_the_confirmed_rows` asserts the About page publishes no second panel; `docs/images/320-about-{en,ru}.png`            |
| Copy logs moved to the page                                                | `pages/diagnostics.slint` page heading                                           | UIA “the diagnostics page offers Copy logs”, “the Copy logs action confirms it copied the log entries”                                                                                                                                |
| No device-error banner on the page                                         | `app.slint` device-page exclusion                                                | guard test asserts the exclusion; UIA “the diagnostics page shows no device error banner”                                                                                                                                             |
| Legacy path shows no page and no item                                      | `AppState.modular`, never set by `desktop/src/app/` or `view.rs`/`controller.rs` | guard test asserts the flag default, both Slint conditions and the absence of `set_modular` in the legacy backends; the legacy Settings page keeps its own diagnostics panel behind the same flag                                     |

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
| Back / Save ZIP / Open GitHub issue              | source guard asserts the three actions; UIA invokes Save ZIP and the issue button; Back/Done return to the device step                                                                                                                                                                                                               |
| Done step with archive name, issue and Done      | UIA done-step checks and screenshots `docs/images/320-diagnostics-done-{en,ru}.png`                                                                                                                                                                                                                                                  |
| Demo/unsupported honest status                   | UIA “Simulated device data” marker on the virtual device and the unanswered probe results; headless `the_demo_device_is_named_as_simulated_on_the_diagnostics_page`                                                                                                                                                                  |

## Backend contract

| Criterion                                                                                                | Evidence                                                                                                                                                                                                                                                                                                    |
| -------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Probes run through `run_diagnostics_in_generation` with progress from typed commands                     | headless `the_diagnostics_page_runs_the_three_probes_and_saves_the_reviewed_archive` (run, rows, frames, manifest); the run itself is exercised by `core/crates/session/tests/probe_diagnostics.rs`                                                                                                         |
| Generation/epoch guard, no mixed report                                                                  | #333 tests `a_generation_replaced_during_a_probe_run_returns_no_report`, `a_replaced_generation_never_starts_a_probe_run`; the page clears rows and shows the typed cause without a report (headless apply-path test covers the failure branch state)                                                       |
| `Set_note` before `export_diagnostics_report`                                                            | headless test writes “left earbud pops” through `diagnostic-note` and asserts it in the manifest; the note never enters the issue URL (UIA issue check)                                                                                                                                                     |
| `Unidentified` → honest “diagnostics unavailable” + capture export                                       | headless `an_unidentified_device_offers_the_capture_without_probes`: review shows the typed failure, Save ZIP writes a capture manifest with `probeCount` 0 and a null model; `core/crates/session/tests/probe_diagnostics.rs::an_unidentified_device_refuses_the_run_without_claiming_reads_are_available` |
| Save through the native save-dialog seam on a blocking task, result tied to the selection token          | `desktop/src/pilot/app_diagnostics.rs` (`spawn_blocking` chooser, `DiagnosticsSaved` selection check); headless `a_save_of_a_replaced_selection_never_changes_the_new_page`                                                                                                                                 |
| Prefilled issue URL from `DiagnosticSession::issue_url`, opened only by its button, no ids, no auto-send | UIA records the URL through the debug seam and asserts model + `state` present, address/device name/note absent; no browser is opened by the scenario; only `diagnostic-open-issue` calls the opener                                                                                                        |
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

The archive's `frames.jsonl` is non-empty; neither the archive nor the recorded issue URL contains
`00:00:00:00:00:01`, the device name or a serial number.

## Tests added

- `desktop/src/pilot/app_wiring.rs` tests: `the_diagnostics_page_runs_the_three_probes_and_saves_the_reviewed_archive`,
  `an_unidentified_device_offers_the_capture_without_probes`, `cancelling_the_capture_leaves_no_review_or_result`,
  `a_save_of_a_replaced_selection_never_changes_the_new_page`,
  `the_diagnostics_page_and_its_entry_are_gated_by_the_modular_flag`,
  `the_demo_device_is_named_as_simulated_on_the_diagnostics_page` (the first five also cover the probe transport,
  archive redaction and the route into the page).
- `desktop/tests/translations.rs` covers the ~33 new static strings in all fifteen language documents (21 tests pass).
- The shared UI Automation scenario gained the diagnostics phase; the About-page export phase was removed.

## Gate

The Windows gate and its command output are in `docs/evidence/320-gate-windows.txt`; it ran on the product tree
`fe5d0dc30` and covers `cargo fmt --all --check`, clippy for `openscq30-lib`, `openscq30-desktop` and
`openscq30-android` with `-D warnings`, `cargo test -p openscq30-lib -p openscq30-desktop`, the 64-test Python suite,
`cargo test -p openscq30-cli --test device` (30 passed) and the desktop build. UI Automation: EN 480 checks and RU
480 checks, 0 failures in each language.

## Limitations

- Virtual transport only (the UIA opener reproduces the Liberty 4 Pro responder); physical-device acceptance stays with
  the platform owners (#275/#277). The battery and charging probes time out on that responder and the evidence records
  that typed result rather than simulating an answer.
- English and Russian were driven through UIA; the other thirteen languages are covered by the translation
  completeness test, not by the scenario.
- Linux and Android host checks remain CI's; this evidence is the Windows release-client gate.
