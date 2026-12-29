# #333 Evidence: read-only diagnostics probes and the report export

All results below belong to the virtual transport unless a line says otherwise; no physical device was used for this
ticket. The tests use synthetic serials and the checked-in masked captures, so this file names no address or serial
number. The design — including the probe reply window and the device-initiated frames that can complete it — is
recorded in `docs/adr/0005-diagnostics-probes.md`.

## Probe catalog and statuses

| Criterion                                                                    | Entry point                                        | Test                                                                                                                                               |
| ---------------------------------------------------------------------------- | -------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| exactly three read-only commands `01 01`, `01 03`, `01 04`; no write command | `openscl4_diagnostics::PROBES`, `ProbeId::command` | `core/crates/diagnostics/tests/probes.rs::the_catalog_is_exactly_three_read_only_probes`, `...::the_catalog_commands_are_the_three_reviewed_reads` |
| `Ok` for a reviewed non-empty reply                                          | `ProbeResult::from_reply`                          | `...::a_battery_reply_is_published_as_a_reviewed_short_layout`                                                                                     |
| `Empty` for an empty acknowledgement                                         | `ProbeResult::from_reply`                          | `...::an_empty_reply_is_reported_as_empty`                                                                                                         |
| `Timeout` keeps status and elapsed time                                      | `ProbeResult::timeout`                             | `...::a_silent_probe_keeps_its_timeout_and_elapsed_time`                                                                                           |
| `ChecksumError` and `Unexpected` for framing failures                        | `ProbeResult::rejected`                            | `...::a_checksum_rejection_is_a_checksum_error_and_other_framing_errors_are_unexpected`                                                            |
| `Unexpected` for an unreviewed payload, bytes never published                | `ProbeResult::from_reply`                          | `...::an_unreviewed_reply_payload_is_unexpected_and_never_published`                                                                               |

The catalog timeout is 4 s for the state probe and 3 s for the battery and charging probes, the measured values of
the donor. The session executes each probe through the ordinary command queue with its own reply window (admission
to `admission + catalog timeout`, including the send), so the `Timeout` result is produced by the session test
rather than by the constructor alone. The reply is the first inbound frame carrying the probe's command that was
read after the request started; a device-initiated frame with another command inside the window leaves its deadline
in place, and a rejection inside the window becomes `ChecksumError`/`Unexpected` for that probe.

## Session execution, generation guard and statuses end to end

Tests: `core/crates/session/tests/probe_diagnostics.rs` (virtual A3027 with a synthetic state serial).

- `the_session_runs_the_three_read_only_probes_and_returns_a_typed_report` — one `SessionHandle` runs all three
  probes through `run_diagnostics_in_generation`; every result is `Ok`, the report names the public model code,
  every transmitted command is read-only (`command[1] & 0x80 == 0`), and the serial is absent from the manifest,
  the issue URL, the report's `Debug` form and the published session events.
- `a_silent_probe_times_out_without_failing_the_other_probes` — the battery probe reports `Timeout` after its
  3 s window while the state and charging probes still report `Ok`.
- `an_empty_reply_is_reported_as_empty` — an empty `01 03` acknowledgement is `Empty` without published bytes.
- `an_unreviewed_reply_payload_is_unexpected_and_not_published` — a serial-shaped `01 03` body is `Unexpected` and
  never reaches the manifest.
- `a_bad_checksum_reply_is_reported_as_checksum_error` — a corrupted reply frame is rejected by the decoder and
  reaches the probe as `ChecksumError`; the following probe still runs.
- `a_replaced_generation_never_starts_a_probe_run` — a run requested with a generation other than the confirmed
  connection's is refused before any probe frame (`DiagnosticRunError::GenerationChanged`).
- `a_generation_replaced_during_a_probe_run_returns_no_report` — the virtual device drops its link on the
  charging probe of the first connection; the session reconnects on a replaced generation under
  `ReconnectPolicy::Internal`. The run returns `Command(Disconnected)` (or `GenerationChanged` when the
  replacement is already visible) and never a partial report; a command stamped with the old generation is then
  refused with `NotReady`, and only a fresh run on the new generation produces a report. This covers the guard
  for a replacement while a probe is in flight, not only a stale generation before the run.
- `an_unidentified_device_refuses_the_run_without_claiming_reads_are_available` — a valid-framing state that names
  no registered model leaves the session `Unidentified`; the run returns `DiagnosticRunError::Unidentified` before
  any probe frame, its message says the device is unidentified and does not claim that reads are still available.
  This is the typed cause #320 shows as "diagnostics unavailable" while the capture export stays available.
- `the_report_export_writes_the_manifest_probes_and_the_captured_frames` — `export_diagnostics_report` writes the
  ZIP on a blocking task; the report takes the optional user note through `with_note`, the manifest carries
  schema, model, `note`, three probe results, the frame count and the redaction flags, `frames.jsonl` comes from
  the opt-in `WireTap` capture, and neither the serial text nor its hexadecimal form appears in the archive.

## Redaction before the manifest

Tests: `core/crates/diagnostics/tests/probes.rs`, `core/crates/diagnostics/tests/wire_tap.rs`,
`core/crates/session/tests/diagnostics.rs`.

- `the_a3062_serial_is_masked_before_the_manifest` — the A3062 state serial (body offsets `7..23` of the
  95-byte body; the captured frame is 105 bytes) is zeroed in `responseHex` before the manifest is built, with a
  user note set on the same report.
- `the_a3954_device_and_case_serials_are_masked_before_the_manifest` — both the 16-byte device serial and the
  6-byte case serial (body offsets `16..32` and `38..44` of the 165-byte body; the captured frame is 175 bytes)
  are zeroed in `responseHex`.
- `wire_tap.rs` and `session/tests/diagnostics.rs` keep covering the capture side: a state frame with an
  unreviewed layout is metadata only, a `0B 01` page keeps no payload, and no device, case or peer address reaches
  the archive or a published state. The new reviewed `01 03`/`01 04` short layouts are covered by the probe tests
  above and by the catalog-level `from_reply` classification.

## Manifest, ZIP entries and issue URL

The manifest is schema 2 and always carries `note`: an empty string by default, or the optional free-form note
the #320 review step supplies through `DiagnosticSession::set_note`/`with_note` before the report is exported.
The app never fills it from the device, escaping is serde's JSON string escaping, and the note never enters the
prefilled issue URL.

- `the_manifest_carries_the_schema_model_probes_frame_count_and_redaction_flags` — `schema`, `model`,
  `note` (empty by default), `probes[].id/status/elapsedMs`, `probeCount`, `frameCount`, and
  `redaction.serials/addresses/unreviewedResponses`.
- `the_optional_note_is_escaped_in_the_manifest_and_kept_out_of_the_issue_url` — quotes, backslashes, newlines,
  tabs and non-ASCII text round-trip through `manifest_json`; `with_note` is the owning form; the issue URL does
  not contain the note text.
- `the_export_contains_the_three_entries_and_the_sanitized_capture` — the in-memory `export_zip` returns exactly
  `manifest.json`, `frames.jsonl` and `README.txt`, leaves the report unchanged, carries the note in the
  manifest, keeps the serial out of both entries, and `README.txt` names the optional note and warns that it is
  user text.
- `the_file_export_replaces_the_destination_and_keeps_the_manifest` — the atomic file export replaces a previous
  file only through the finalized temporary archive.
- `the_issue_url_names_only_the_model_and_probe_statuses` — the prefilled URL names the public code and the probe
  statuses only; the synthetic serial is absent in text and hexadecimal form and no user note is included.

## Gate

The Windows gate and its command output are recorded in `docs/evidence/333-gate-windows.txt`; it ran at revision
`2b17d1b7` (the review fixes for PR `#335`, after the `51c8e4c0` product commit). It covers
`cargo fmt --all --check`, the core Clippy command on `openscl4-diagnostics`, `openscl4-session` and
`openscl4-transport-mock` with `-D warnings`, the release-client Clippy command on `openscq30-lib`,
`openscq30-desktop` and `openscq30-android` with `-D warnings`, the core tests, the release-client tests
`openscq30-lib` + `openscq30-desktop`, `cargo test -p openscq30-cli --test device` (30 passed) and the 64-test
Python suite.
