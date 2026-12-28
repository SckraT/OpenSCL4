# Developing OpenSCL4

Start with the [README](../README.md) for product scope and platform status. Build setup is in [Windows](build-windows.md), [Android](build-android.md), [Linux](build-linux.md) and [the common release guide](build-release.md). Current development uses Android Compose and `desktop/` Slint. See [upstream history](history/upstream.md) for the retired libcosmic client.

## Boundaries and device state

- `core/crates/` provides the modular protocols, models and session. The remaining Android adapter can enable the previous drivers in `lib/src/devices/`. `lib/src/api/` exposes device operations, equalizer transfer and quick preset activation; `lib/src/storage/` owns persisted data.
- `lib/src/client/` contains shared availability/grouping rules, battery interpretation, sound-mode scales, equalizer input validation, quick toggles, preset matching, and the mapping from each model to its device art and kind (`lib/src/client/device_art.rs`). Both clients consume it; the illustration files, Bluetooth transports, permissions and UI lifecycle remain platform-specific.
- `android/src/` is the UniFFI adapter; `android/app/` contains Kotlin wrappers, Compose UI, services, notifications and widgets. Setting values still cross the binding as JSON inside the native API records.
- `desktop/src/pilot/` connects the standard Slint window in `desktop/ui/` and the shared tray in `desktop/src/app/` to one modular session. The desktop client ships on Windows and Linux: text that names the system, its settings or where a device is paired has each platform's wording through `AppState.linux`, and the system's own settings pages open through `desktop/src/system_settings.rs`.

The device is the source of truth. Desktop and CLI observe the confirmed state through `SessionHandle` and submit typed commands. The previous Android route still uses `OpenSCQ30Device`. A successful preset activation and a preset matching current settings are different concepts. The successful-activation mark lasts for the current connection. Saved presets persist. [Glossary](../GLOSSARY.md) · [Shared behavior decision](adr/0001-compose-slint-shared-behavior.md)

Keep native types and Kotlin wrappers synchronized. Regenerate bindings through Gradle when the exported API changes. Shared examples in `lib/tests/fixtures/client_rules.json` check behavior on both sides of the Android boundary.

## Device control during the migration

Trace the issue to its client or pilot entry point before editing, and verify the result through that path.

- **Release clients.** Desktop starts the modular window by default. Android defaults to the modular session and preserves an explicit backend choice. Removing the Android legacy path is tracked in #528.
- **Modular pilot.** `openscl4 pilot` starts a `SessionHandle` through `SessionRunner` from the modular core. Follow that path for pilot and session changes.
- **Desktop.** Both `openscl4` without arguments and its standalone alias `openscl4 --desktop-pilot` open the existing `desktop/ui/app.slint` window. Other arguments go to the CLI. The layout editor and the overview use the same confirmed Comfort and Power pages. Users can import compatible EQ profiles from `config.toml` into the versioned library without modifying the source or sending a command to the device. The window presents one catalog — the virtual Liberty 4 Pro the contract tests reproduce, then every saved record of the release client whose model the modular core implements (all forty registered codes, matched through the shared registry; a record without a driver is a card that names its reason instead of disappearing) — through the window's own device cards. A card's Connect (or Open) opens that entry through one serialized `Lifecycle` worker, which closes the previous session and waits for its transport release before opening the next one: one `SessionRunner`, one `SessionHandle` and one snapshot subscription own the active session, a device switch never leaves the previous transport behind, and the debug-only `OPENSCL4_PILOT_TEST_OPENER=virtual` seam requires `OPENSCL4_CONFIG_DIR` to point to a dedicated existing directory under the system temporary directory, separate from the regular OpenSCL4 configuration. After profile import and catalog loading succeed, the seam inserts the three fixture records at unused addresses, keeps them across launches and answers each entry with the virtual responder of its own model (the Liberty 4 Pro, the Space One Pro, the P20i/P25i/R50i and the two P31i/R60i family codes), so the saved-record path runs without Bluetooth; a registered model without a virtual responder is refused with its typed cause instead of another model answering for it (a release build ignores it). The session, not the saved record, confirms the model: a snapshot is attributed to the record only when the session identified that record's public code, a session that answers as another model leaves the record blocked with the expected and detected public codes on its card while the worker that opened it closes it and waits for its transport release, and only a later attempt for the record clears the block; a snapshot of an attempt the window already replaced stays with its own epoch and cannot change the shown record's state. The virtual regression scenario drives the ordinary AppWindow route (the normal `--desktop-pilot` start, not `OPENSCL4_PILOT_WINDOW`) through the saved A3954, A3062 and A3949 records: one session at a time, the previous transport released before the next open, a late snapshot ignored, and no address, serial or Bluetooth name on a card. The first start imports the OpenSCL4 1.x profiles and quick presets through the shared atomic migration before the catalog opens the same database (`#273`, `#180`): the source stays read-only, the versioned store is published atomically before the completion marker, an interrupted import repeats its idempotent merge from the retained snapshot, and a failed import activates no store and leaves the library read-only with its stable code. The saved window presentation — theme, accent, content scale and the user's card order — is resolved once in `desktop/src/presentation.rs` and applied to this window (`presentation::resolve`/`apply`/`apply_title_bar`), and the overview's blocks follow the saved order, so an update from 1.x opens the window the user configured rather than the defaults (`#139`, `#273`). The app's own Settings page is part of this window too (`desktop/src/pilot/app_preferences.rs`): its language, theme, accent, content scale, device colour, one-earbud badge, home-screen card order and notification-area values come from the same `openscl4-config.toml` through the release client's own `Config`/`Presentation`/`TrayBinding`, so both entries give the same saved window. A change is saved at once and applied without opening another session: the theme, accent, content scale, device colour, badge, card order, tray icon and `closeToTray` are redrawn, and the app language selects the bundled translation at once (Slint re-evaluates its `@tr` bindings) while the words this window materialized from the library are filled again in it. The shared Toggle, CheckRow, Segmented and Swatch controls are keyboard stops because the settings binding publishes `AppState.app-controls-focusable` (`#346`), while the comparison stand (`ui/pilot.slint`) is not a page entry and keeps its previous chain. The notification area's menu sections stay `#268`'s deferred work, so the pilot hides their choice checkboxes instead of showing controls it does not answer; the device pages' Add, Forget and Cancel are wired by `#301`, so that milestone's pilot limit no longer gates them while it still hides the controls this backend does not answer (`#299`, `#301`). The Add action opens the release window's own `pages/add_device.slint` dialog over the modular catalog path (`desktop/src/pilot/app_catalog.rs`): the platform's paired-device discovery is `openscq30_lib::Discovery` over the platform `DiscoverySource` (`desktop/src/pilot/catalog_source.rs`: WinRT Bluetooth Classic on Windows, BlueZ over D-Bus on Linux, `Unavailable` on the other systems), and the saved-record write and removal are the shared `openscq30_lib::storage::SavedDevicesStore` over the app's database, so the record the window adds is the record the release client would add and its card opens through the same platform transport (a debug build substitutes that discovery with one synthetic paired device of the chosen model through the debug-only `OPENSCL4_PILOT_TEST_DISCOVERY` seam, so the UI Automation scenario writes the same record without Bluetooth); the catalog classifies its own refusals as `CatalogFailure` and the dialog shows the release dialog's existing message keys (`connect.not-found`, `add.failed`, the Bluetooth-off banner), while a stored model the modular core has no driver for stays a card that names the reason instead of a claimed connection, and the dialog's demo mode is not offered because the modular window has no transport for a saved demonstration record (the virtual entry is its demo device, `#298`), so that control is hidden rather than writing a record the window could never open. Forget releases the record's session and transport through the one `Lifecycle` worker before the catalog write removes the saved record, and the records and saved data of the other devices stay. That catalog write is `SavedDevicesStore::remove` over the same database: it removes the paired-device row only, while profiles and quick presets are keyed by model and are not part of that row, so the saved data of the forgotten device stays as well, exactly as it does after the release window's own Forget; the shared Forget dialog's "together with its profiles and presets in the app" wording overpromises in both windows, which this branch records rather than changes (`#301`). Cancel, Disconnect and a repeated Connect are requests of that same worker: Cancel drops a discovery that is still running or closes and releases the session that already exists, the epoch moves on so the result of a cancelled opening cannot reach the connected stage, and a repeated Connect starts only after the previous transport was released. The remembered multipoint sources' Forget stays the session's peer command, outside this catalog. The saved-record tests run that flow with an isolated 1.x database and the virtual test transport: `pilot::app_wiring::tests::a_device_added_through_the_modular_catalog_path_is_stored_and_connects_from_the_window` goes from the dialog's model choice through the catalog write to the connected session, and its neighbours cover the cancelled discovery, the superseded search whose stale row writes no record, the one session owner of Cancel/Disconnect/Connect and the Forget release order. The window's existing `AppState`/`Actions` show the confirmed model, firmware, batteries and sound-mode scale; a requested scale position is a typed `SessionCommand`, and the scale and the card change only when a fresh confirmed snapshot reports them. The same confirmed snapshot drives the existing Equalizer page: its bands, chart, decibel range and availability come from the confirmed curve and the core's model rule and gain constants, a band move is the session's live equalizer value bound to the shown connection generation, and a typed admission refusal is the page's own localized result (the A3949 custom-curve refusal is the measured case). A queued live value is only pending: while it awaits a confirmed snapshot the page shows it separately, and a value the confirmed state cannot carry is reported as unconfirmed after the bounded settle window, with the last confirmed curve still shown; queueing a value and the settle deadline are not confirmations. The existing device pages are filled from the confirmed state and its capabilities: Controls (the model's reported button gestures, the earbud side choice and the acknowledged button reset), Connections (the multipoint flag and the remembered sources, addressed by an opaque peer identity through a session-local ordinal that survives a reorder), Case (the four charging-case features, the prompt language written with `SetCaseLanguage` and the case's read-back status), Sound and effects (LDAC, with the shared `ldac_availability` reason and wording when one earbud makes it read-only, and the spatial-audio, gaming-mode and prompt flags the model reports) and About the device (the confirmed firmware, the per-earbud charging flags the core decodes, the TWS status and the host device the model's legacy registration reports). The remaining device pages are filled from the shared settings catalog (`openscq30_lib::client::catalog`, the mapping `openscl4 device` prints) with the shared groups rule, so a setting lands on the same page and keeps the same legacy id and translated name as in the release window: Comfort (the high-volume limiter, wearing detection, Easy Chat and sound leak compensation), Power (auto power off, the low-battery, voice and D1301 prompt flags and the acknowledged power-off action), Sleep (the D1301 listening modes, auto-switch-once-asleep and the targeted auto-stop timer), Lights (the A3876 colorful lights), Alarms (the D1301 alarm list read with `ReadAlarms` and written with `SetAlarm`/`DeleteAlarm`) and Other (the press sensitivity and ambient-sound prompt of the families that report them); the matrix's exceptions are explicit in the catalog and in the window instead of only in a pull request: the A3955 `immersiveExperience` is acknowledgement-only with no readable state, the A3031/A3951 side tone is read-only with no legacy write body, and the overview's Comfort and Power cards are not materialized although their pages are wired from the catalog. An acknowledgement-only action is an action row that reports its typed result and never echoes a value the state does not report; a targeted report keeps its own fresh read-back; a page appears only while its confirmed state reports a setting for it. A value the state reports but cannot change stays visible read-only with the shared reason; a lost or unconfirmed link keeps the confirmed rows on screen and only disables their inputs, and a fresh synchronization enables them again. The window's own diagnostics page (`desktop/ui/pages/diagnostics.slint`, `desktop/src/pilot/app_diagnostics.rs`, `#320`) runs the modular core's three read-only probes (`01 01`, `01 03`, `01 04`) through `SessionHandle::run_diagnostics_in_generation` as a device → capture → review → done flow: Start capture enables the session's opt-in frame capture, the page shows `N of 3 probes` from the session's own `CommandCompleted` events and the probe rows as they settle, and Cancel drops a run in flight without a result. A completed run is a value carrying the typed probe results and the sanitized `WireTap` capture; the review lists each probe's typed end (an unanswered probe is `No answer`, never invented data), warns the user not to write a serial number, Bluetooth address or personal data into the optional note, and shows what the archive will carry. The note is user text that reaches only the local manifest through `DiagnosticSession::with_note`; the archive is written by `SessionHandle::export_diagnostics_report` through a path the platform save dialog chooses on a blocking thread (a debug build lets the UI Automation scenario name it with `OPENSCL4_PILOT_TEST_EXPORT_PATH`, and it records the prefilled issue URL with `OPENSCL4_PILOT_TEST_OPEN_URI_PATH` instead of opening a browser). `DiagnosticRunError::Unidentified` keeps the page's honest "diagnostics unavailable" state and offers only the capture export (`export_diagnostics`, a manifest with no probes), and a run whose connection was lost or replaced keeps no partial result. The prefilled issue URL comes from `DiagnosticSession::issue_url` and is opened only by its own button; no result or archive leaves the machine automatically, and no device, case or peer address or serial number reaches the page, the logs or the archive. A save that finishes after a device switch is dropped by the selection token it was submitted under. The modular window shows the page in its sidebar and offers an "Open diagnostics" row in Settings. The existing Quick presets page and the Equalizer page's saved-profile panel are filled from the same versioned store: a saved entry is applied through the same `ApplyQuickPreset` command as the rest of the window, a created preset captures the confirmed sound mode and curve, and the applied mark (the preset applied last on this connection, while the confirmed settings still carry its values) is kept apart from the matching mark (the shared preset rule): a preset created from the current values matches without being applied, and a value changed after an application clears the applied mark. The Equalizer page's import/export panels move profiles in the release client's own `openscq30-equalizer-profiles.json` format (`[{name, volumeAdjustments: dB}]`): a file is previewed with the shared client rule before the versioned store is written, one unusable profile blocks the whole file, a file that is not a profiles file, is too large or cannot be read is a typed note, and the stored records stay as they were. The export writes the measured visible bands of the selected records, so it re-imports to the same profiles, and the library survives a restart; a debug build lets the UI Automation scenario name the import and export files with `OPENSCL4_PILOT_TEST_PROFILE_IMPORT_PATH` and `OPENSCL4_PILOT_TEST_PROFILE_EXPORT_PATH`. The Quick presets page's editor lists every stored field with its enabled flag, saves a toggle immediately and reloads a preset's values from the confirmed state while keeping that choice; applying writes only the supported enabled fields, so the fields the model cannot write and a partially confirmed application are named on the page instead of silently narrowing the preset. The Sound mode page is chosen from the confirmed snapshot and the model's capabilities: the A3954 defaults to the 1–11 scale and honors the saved `soundModeView` choice. Its optional tiles and the tray share the positioned command and remembered strengths. A model without a position scale is drawn as tiles of the ambient modes its legacy registration offers (the A3062 and the rest of the ambient family) whose click sends `SetAmbientSoundMode`, and the shared four-byte ambient family adds rows for its noise-canceling and transparency sub-modes (`SetAmbientNoiseCancelingMode`, `SetTransparencyMode`) in the model's own registration order; a requested mode never replaces a confirmed one, and a lost link keeps the last confirmed mode and rows on the page. Known limits are named in the module and covered by a fixture test per differing contract: the A3951's sub-modes are echoed but not selectable in the core. The other families publish the confirmed sub-mode rows the shared catalog carries: the packed A3035/A3040/A3062 blocks and the D1202 family's seven-byte block contribute select, range and toggle rows (their writes are the model's own `06 81` control frame), and the extended A3947/A3955, dual six-byte and A3959 blocks contribute the same catalog rows. The D1301's boolean noise-canceling flag is a named limit too: the core reports and writes it (`SetNoiseCanceling`), but the model confirms no sound mode, so the page draws no control for it instead of a new row shape. The device's own factory preset chips come from the modular core's tables, for every model whose legacy registration names one: the twenty-two-preset tables (and the type-2 variant) are shown as their first eight chips plus the "All profiles (22)" link that expands the rest, the smaller tables (the C30i's one, the D1101's six and the Motion+'s six) as their chips, and the A3909's identifiers carry the shared legacy names; the confirmed preset id selects the chip, a click sends the typed `ApplyQuickPreset` preset command — the same path the saved presets and the CLI's `presetEqualizerProfile` setting use, so the session's order with a live equalizer value and its read-back confirmation are the core's — and a preset write the device did not confirm is reported by the existing banner. The A3949 has no custom preset (`custom_preset_id: None`), so its curve is shown read-only with the page's own words and, in the closed pilot, one earbud disables the chips exactly as it removes the curve; The Motion+'s whole-decibel nine-band curve has no visible layout on this page, so it keeps its chips without an editable band view; the A3909's captured pair reports the earbuds as disconnected to each other, so the one-earbud rule keeps its equalizer page closed while its factory chips and names are already in the catalog and the CLI. The window's one error banner belongs to one typed command identity: a result of another command or of a connection generation the window no longer shows cannot replace the banner or make Retry repeat a different request, a mode result does not touch the settings or equalizer banner and vice versa, and Retry repeats exactly the failed command while its generation is still shown. The banner also distinguishes a request refused before any frame ("the device kept its previous value") from a write that may have reached the device but was not confirmed ("its current value is unknown", the last confirmed snapshot stays visible). The notification area keeps the app while a host shows its icon and `closeToTray` is on (the default): closing the window hides it and keeps the one session, Open and Connect show or reopen it without a second connection, a second start of the app asks the hidden window to show and ends without a session of its own, Quit ends the session after the event loop returns and waits for its transport release, and losing the tray host brings back only a window the user closed into the tray (a visible, background or hand-minimized window keeps its state and focus). Without a hosted icon or with `closeToTray = false`, closing the window ends the app. The previous separate pilot window (`ui/pilot.slint`) is kept only as the comparison stand behind the explicit `OPENSCL4_PILOT_WINDOW` developer opt-in, with its own headless tests; a normal `--desktop-pilot` start never presents it. `scripts/pilot-app-check.ps1` drives this window through UI Automation in English and Russian (`-ReleaseWindow` drives the release window's own default start through the same helpers, `#346`): the saved-record catalog and its Connect, Add and Forget actions, the overview's confirmed values and keyboard scale, a saved Space One Pro record's ambient-mode tiles with their confirmed change, the P20i/P25i/R50i record's factory preset chips and read-only curve with a confirmed preset selection, the equalizer page and a band write confirmed after the settle window, each wired device page (including the Comfort and Power pages the shared catalog fills), the diagnostics page with its three read-only probes, review, local archive and prefilled issue, and (with the notification area on) closing to the tray and restoring by a second start; its committed evidence is `docs/evidence/integration-1.3-<language>-{checks,uia}.txt` with the `docs/images/integration-1.3-*.png` screenshots, and the app's own session log proves one session opened at a time and the last one closed before the process left. The virtual-device end-to-end coverage of the migration and the saved preset is the Rust test `pilot::app_wiring::tests::a_migrated_preset_is_applied_on_the_virtual_a3954_through_the_appwindow`, beside the tray, settings, diagnostics and presentation tests in the same module. The shared lower-case 1.x preset normalization and the model-code helper live with #274 (`lib/src/client/saved_presets.rs`); this branch does not include #274, so the desktop library adapter keeps the 1.x field spellings it already had and the import maps a known model to its public code, as #273 records.
- **CLI device settings.** `openscl4 device` selects a saved device and reads or writes its settings through the same `SessionHandle`. A saved demonstration device is served by that model's virtual responder, so the flow runs without Bluetooth; a real saved device opens through the Windows RFCOMM or Linux BlueZ transport. [CLI settings contract](#cli-settings-contract)
- **Android pilot.** The Compose pilot in `android/app/src/main/java/com/oppzippy/openscq30/features/modular/` opens the virtual A3954 through the UniFFI bridge in `android/src/modular/`. `ModularDeviceService` owns the session object and its one subscription and serializes open, close and the whole mode cycle; a reopen waits for the previous link and registration to be released, a re-entered screen cannot overlap an accepted cycle, and listener revisions of a replaced session or an older revision of one registration are ignored. The screen only observes typed revisions and write results and can be left without closing the session: leaving the screen preserves the accepted operation. An explicit close ends the queue before it waits for an accepted cycle, so a restore write cannot follow the click. The listener is called without the bridge's state lock, so it may release its own subscription from inside the callback. The existing `AutoConnectCoordinator` is the single owner of opening and reopening that session: a manual request, an allowed OS event and the session's typed loss share one queue, at most one attempt runs at a time and it releases the previous socket first, a loss starts recovery without another OS event inside the 30-second window, the autoconnect toggle gates only OS-event starts while an active session recovers with the toggle off, an explicit disconnect cancels pending attempts, and the screen keeps the last confirmed snapshot while recovering and shows the typed cause with Retry after the window. `AutoConnectService` forwards eligible OS events with their device identity. A manual pilot launch binds the queue to a single saved, non-demo A3954 when available. Queued OS starts recheck the selected address and autoconnect toggle, and explicit disconnect clears the binding. Retry waits for the expired attempt and releases any socket it opened. The confirmed snapshot now carries the settings projection (sound-mode options with their write admission, the equalizer curve and LDAC) that the Android adapter derives from `openscl4-models`; `ModularDeviceService` exposes the sound-mode, quick-preset and LDAC writes with the session's typed results. The Compose screen, notification, settings widget and LDAC tile consume one shared Kotlin flow, so every surface shows the same confirmed revision, a late revision of a replaced session is ignored, and no surface representation carries a MAC address or serial number (the widget falls back to the public model code or its localized fallback name). The surface presenter starts with the application process, so a session opened by an allowed OS event before the pilot screen is reflected in the system surfaces too. Revisions are ordered by the coordinator's monotonic surface sequence, not by the per-connection generation that every new `SessionRunner` restarts from one, and a write result of a replaced session is dropped by its session token. The notification and the widget offer explicit Disconnect and Retry actions through the modular action receiver to the same coordinator; the notification reuses the device service channel and id and stays non-ongoing, and while the legacy device service runs it owns the device notification, widget state and tile value, so the modular surfaces are suppressed until it stops. The settings projection only translates the shared core's public capabilities, confirmed-state predicates and typed errors; the pilot offers no writable transparency position because the core names none. The quick-preset action captures the confirmed fields and applies them through `ApplyQuickPreset`. At application start the shared `merge_legacy_profiles` import carries the 1.x `openscq30_lib.sqlite` database into the versioned `profiles.json` store: it reads the source read-only, retains a `legacy-profiles.sqlite` snapshot beside it, adds the profiles and quick presets whose model and name the store does not have yet and publishes the complete store atomically, so an existing store a pilot build saved first keeps its records and a repeated start adds nothing. A start that finds only the published store, with neither the 1.x database nor its retained snapshot, is the completed state already on disk: it is marked and read normally instead of being reported as an incomplete import. A versioned `profiles-migration.json` marker records the completed import; the first marker format recorded an activation without a merge, so that marker is re-run instead of trusted. A marker write that fails after the store was published keeps the typed cause and the retry, and the migrated preset library reports the incomplete import instead of listing the store, so an unfinished import is never presented as active; a marker whose store was lost or is unreadable is a typed cause with a repair retry instead of an empty library. A Room quick preset slot is resolved by the model and preset name it stored: the slot's 1.x spelling goes through the shared stored-model-code rule (the public code of a known model, the verbatim name of an unknown one), and applying one writes the stored sound mode, level and equalizer through the shared saved-preset conversions the Desktop pilot uses; every other 1.x field stays in the store and is reported as omitted, including a stored level of a model that writes only the mode. The 1.x database keeps the saved devices and the manual equalizer-profile import, and the widget, tile and application preferences are not touched by the migration (#274). The legacy notification builder is scoped to the legacy foreground service and its connection model, so the pilot renders the same device notification on the same channel and id itself; while the legacy service runs, the modular surfaces are suppressed and the legacy service owns the notification, widget and tile. At process start the presenter publishes the inactive surface, so a Ready widget state cached by the previous process cannot survive without a live session. A Disconnect or Retry request carries the surface sequence and the process identity it was built for: an action of a replaced session or of a previous process is ignored, and the action runs inside a bounded broadcast budget. Reopening the pilot screen does not open a session that ended with a typed cause; the explicit Retry action stays the way out. The quick preset carries exactly the model's measured band count, and the adapter pads a shorter projected curve to the shared ten-band setting by the core's own rule. Every setting action is bound to the session token carried by the displayed snapshot and the coordinator re-checks a queued surface action's revision before acting, so a write or a disconnect decided from a replaced snapshot never reaches the new session. A failed surface publication keeps the latest revision pending and retries it; the pending pair, its owner and the delivery are decided under one lock, so a late retry can neither overwrite a newer revision nor reuse an old owner. A cancelled recovery attempt releases the socket it opened, and an explicit Disconnect survives a re-entered screen as a closed session with an explicit Connect action. At process start only a stale modular widget state is cleared, so the legacy widget keeps its paired-device list and connection controls. `ModularSessionService.openDemo()` is the explicit virtual A3954 demo entry point; `ModularSessionService.openReal(target, connector)` is the real Android RFCOMM entry point. Its target carries the paired device address and the RFCOMM service UUID selected for the socket from `BluetoothDevice.uuids` (Android's `BluetoothSocket` does not expose the opened UUID independently, so Kotlin reports the selected UUID together with the remote address read from the connected socket), Kotlin's `AndroidRfcommConnector` owns the `BluetoothSocket` and pushes read chunks from an I/O thread into the bounded Rust queue of `AndroidRfcommLink`, and the provider compares the reported metadata with the target before splitting the link into `LinkTx`/`LinkRx`. A real failure ends in a typed result and never falls back to the demo session or the legacy path. The standard `DeviceService` reaches this entry point by default in the acceptance build (#278). An explicit `Preferences.modularSession` choice survives updates and restarts. Hardware acceptance remains #276. Before any socket opens it chooses the backend: without closed mode the legacy path is unchanged; in closed mode a saved record selects the real RFCOMM target, an explicit A3954 demonstration record selects the virtual demo, and a demonstration record of another model is refused without opening the A3954 simulator or the legacy path. The real target is resolved once per selection from the saved address and the RFCOMM service UUID of `BluetoothDevice.uuids` (the Soundcore vendor service when present, otherwise the serial-port profile), so the D1202 and D1202C public codes are selected by the reported UUID and never by the saved model or the device name; a missing or unreadable saved record, a denied permission or an unavailable device is a typed cause before any socket opens, while the selected backend and address stay with the campaign and a real recovery attempt re-reads the current UUID instead of reusing the old one (when both recorded D1202-family UUIDs are present the real discovered family service is still opened, but the target is marked ambiguous so the session gets no model hint and Rust keeps it read-only without requiring an SPP or another vendor service; the explicit demo reads no RFCOMM UUID). `DeviceServiceConnections` owns the legacy/modular handover: a closed-mode selection cancels the legacy connection and waits for its native cleanup before the modular session may open, a legacy selection waits for the modular release first, and an awaited continuation re-checks the selection generation so a superseded selection opens no socket. A presence/SystemOpen request is handed by the coordinator through the process-wide `LegacyConnectionGate` to the running service's same serialized handover, which releases the legacy connection in the same selection generation and re-reads the closed-mode and autoconnect switches after the wait; a presence event and the DeviceService start of the same device coalesce into one system-originated request (the start intent marks its origin), a manual selection of the pending device marks it manual (autoConnect gates OS events only), disconnect, a stop or another selection during the release invalidates the pending request, a failed release is reported and opens nothing (and aborts a switch back to legacy), the origin is claimed atomically before ownership, and the shared surfaces move to the modular presenter and the connected-state owner flag only after the release and a positive `AutoConnectCoordinator.canOpenSavedDevice` admission. On cold start, the app waits for the matching `DeviceService` start intent so the service takes ownership before opening the session. Only a standalone coordinator without a service handover opens the target directly. Only a saved record is a closed-mode target (an associated address without one is a typed `DEVICE_NOT_FOUND`). Manual selections from the device list, presence events and the session's typed RFCOMM loss go through the same serialized `AutoConnectCoordinator` queue as the pilot session: coinciding requests share one attempt, selecting another device (also after its window ended in `Lost`) releases the previous subscription, queue and socket and drops its confirmed snapshot and token, a late revision of the replaced session is ignored, and the active session still recovers inside the 30-second window with autoconnect off. `DeviceService` exposes the shared `ModularPilotState` flow for the standard screen (#424), keeps the session when the screen leaves and releases it when the service stops. The handover JVM tests cover the backend choice, the legacy→modular wait, superseded selections, the open/subscribe/close counters, release on disconnect/stop, the no-fallback rules, two devices of one model, switching targets and the recovery window; the discovery tests cover the permission, adapter, bonded-device and UUID causes, and MAC log lines use the redacted placeholder. Its Rust bridge tests run with `cargo test --locked -p openscq30-android` and its JVM tests run with `./gradlew testX86_64DebugUnitTest --tests "com.oppzippy.openscq30.features.modular.*" --tests "com.oppzippy.openscq30.features.migration.*" --tests "com.oppzippy.openscq30.features.soundcoredevice.*"` from `android/`.

The modular snapshot also carries the state-backed rows of the shared settings catalog for its confirmed revision: `ModularSnapshot.catalog` publishes the legacy camelCase `SettingId`, the category, the `ModularSettingKind` (control, information or action), the shared `Setting` value with its type, range/options and localized labels, and the availability from `availability::setting_availability` over the same `SettingMap`. Missing rows, an absent optional selection, `false` and `0` stay distinct through the existing JSON setting custom type. `ModularSessionService::write_setting(session_token, revision, setting_id, value_json)` re-checks the service session token (`ModularSessionView.session_token`, which is never reused across a reopen) and the confirmed revision, finds the shared catalog row, validates the decoded value with `catalog::value_is_valid` (type, range/step, options, band count and gain bounds) and dispatches the typed `SessionCommand` that `catalog::command` translates; the sound-mode strength memory is refreshed from every published confirmed snapshot and from the state each catalog write builds on; the two-command D1301 `autoSwitchOnceAsleep` choice runs the shared `catalog::write_sleep_audio` orchestration used by the CLI executor and reports its `SleepAudioPartial` and `SleepAudioMismatch` outcomes as themselves. A read-only equalizer (A3949 `read_only: true`) reports the shared `ReadOnly { ModelWithoutWrite }` reason and accepts no value; an action accepts both its CLI `true` trigger and the `false` placeholder of Kotlin `Setting.Action.toValue()`. A refusal (`StaleSession`, `StaleRevision`, `UnsupportedSetting`, `UnavailableSetting`, `InvalidValue`, `ReadOnly`, `Closed`, `NotReady`) is a typed `ModularWriteResult` before a frame — `StaleSession` only while a newer session is open, because after an explicit close the service has no session and the call is `ModularServiceError::NotOpen`; `Closed` is a still-attached terminal session — and `Applied`, `Accepted`, `AlreadyInState`, `Failed { ConfirmationInterrupted | Unconfirmed | Disconnected }`, `SleepAudioPartial`, `SleepAudioMismatch` keep the session's own outcomes. The targeted D1301 `Readout` (auto-stop timer and alarm list) is connected by #429: the service reads it on the same confirmed revision as the state, publishes the timer/alarm rows with their shared types and limits, applies a targeted write's fresh `AutoStopTimer`/`Alarms` outcome to a new displayed revision of the same session token, refuses the previous revision as stale, and keeps that confirmed read-out on the retained last-confirmed state if the link drops after the report was read; a fresh session starts from an empty read-out; a full five-alarm list does not offer `createAlarm` and an unknown timer enable byte exposes neither timer row. The local profile operations remain wired by #426 and are refused until that task connects their read-out. `ModularDeviceService.writeSetting(settingId, value, expectedRevision, expectedSession)` wraps the call with the typed Kotlin `Value` and the displayed snapshot's token and revision; `ModularPilotSnapshot.catalog` maps the entries to the pilot vocabulary. The Rust tests live in `android/src/modular/catalog_tests.rs` and `lib/tests/catalog_value_validation.rs`, and the real-binding JVM tests in `ModularCatalogTest.kt`.

The closed-mode standard device screen (#424) now consumes that same service-owned state instead of the pilot projection. `DeviceServiceConnection` mirrors `DeviceService.modularPilotState` and the in-process `modularTargetAddress` into `OpenSCQ30RootViewModel`; the view model attributes a shared state to the saved target only when the coordinator's opaque `targetKey` and the publication sequence are newer than the values captured for the selection, so a live old session that publishes after the service handover already shows the new address keeps its old key and is rejected. It adopts a matching session after Activity recreation, configuration rotation or re-entry without opening another one. `ModularDeviceSettingsScreen` reuses the existing `SoundOverview`, `SoundSettingEditor` and group pages, takes every row, type, value and availability from `ModularSnapshot.catalog`, shows the snapshot firmware and the catalog battery rows, and exposes A3062's sub-modes and A3949's read-only equalizer without inventing model rows. Writes go through `ModularDeviceService.writeSetting` with the displayed session token and revision from `ModularSettingsWriter`; pending markers are bound to the display, results are the session's typed `ModularPilotWriteOutcome`, `Accepted` is not shown as a confirmed value, and a result from a replaced session or selection is dropped. A batch keeps pending markers and refuses another submission until its last step has finished, including the wait for the fresh revision between its two writes. A reconnecting or lost snapshot stays visible read-only, shows its typed cause and Retry, and returns to writable only on fresh `Ready`; the positioned scale's second write waits for the fresh revision. The #425 equalizer page uses the shared preset chips, band scale and live-equalizer channel; #426 wires the local equalizer profiles and quick presets, and #430 wires the notification-settings page (two featured-setting slots and two quick-preset slots, also with empty Room tables; a slot change refreshes the shared surface presenter). The closed-mode notification, widget and LDAC tile consume the same confirmed catalog and revision. The default legacy path is unchanged.

The standard-screen JVM suites are `ModularDeviceSettingsContentTest`, `ModularSettingsWriterTest`, `OpenSCQ30RootViewModelTest` and `DeviceServiceConnectionsTest`; the Rust `catalog_tests` add the A3062 sub-mode and mode write and the A3949 exact catalog checks. On the emulator, `ModularDeviceSettingsScreenUiTest` covers hand-built A3954/A3062/A3949 snapshots, sub-mode visibility, read-only equalizer, typed pending/applied/unconfirmed/accepted results, recovery/lost/retry, permission denial, light/dark, 2x font scale, Russian resources and semantics. Those A3062/A3949 snapshots are shaped after the rows and mode options confirmed by the virtual Rust `open_with` tests, not a production open for those models; exhaustive row, value and availability claims remain at the Rust boundary. `ModularDeviceScreenLifecycleTest` runs the standard flow on the real service with the virtual A3954 and verifies NoiseCanceling → Normal → NoiseCanceling, landscape/portrait rotation, Activity recreation, stop/start, a confirmed mode update published while the Activity is stopped and returning to the list keep one session token and one service listener registration (`subscriptionCount`) and advance only confirmed revisions.

The #428 follow-up connects extended sound and connection modes through the same standard path. The shared catalog already supplies the extended sub-modes, wind, manual/adaptive controls, spatial profile and LDAC rows; `ModularSnapshot.peers` adds opaque service-local source tokens, active flags and, since #508, an optional sanitized bounded display label for remembered multipoint sources, never addresses or positions (`docs/adr/0006-multipoint-source-labels.md`). The label is redacted from `Debug`, errors, logs and diagnostics and never addresses a peer. `ModularSessionService::write_peer(session_token, revision, peer_id, action)` resolves a token to the session's stable `PeerId` and returns the same typed `ModularWriteResult`; a reordered list keeps the original target, and a stale revision, unknown token or replaced identity is refused before a wrong source can be addressed. The service caches the last confirmed projection, so a lost link keeps those sources visible read-only in the retained snapshot, while the private `PeerId` table shrinks with the confirmed list and is cleared on close/reopen. The standard Connections page renders `ModularPeerSources`, `ModularSettingsWriter.submitPeerAction` binds the action to the displayed revision and token, and `ModularDeviceSettingsContent` keeps the shared availability/control rules for spatial, LDAC and the other mode rows. A connected source matching the phone's adapter name is labelled and confirmed before disconnecting, with the recovering screen naming the interrupted control and offering Reconnect (#509). A3954's spatial profile change while spatial is disabled remains the session's enable/fresh-read/disable sequence, confirmed with the profile retained; LDAC distinguishes confirmed value, link loss and fresh synchronization without replaying the interrupted command. The evidence and commands are in `docs/evidence/428-android-modes.md`.

The closed Desktop pilot is reproduced without Bluetooth, either as the existing window or headlessly:

```sh
cargo run --locked -p openscq30-desktop -- --desktop-pilot
pwsh scripts/pilot-app-check.ps1 -Language en
cargo test --locked -p openscq30-desktop --lib pilot
```

The backend publishes an overview shortcut only for a page it fills: the device pages and the Sound and effects page from the shared catalog, the Equalizer page and the Presets page keep their "Customize"/"All presets" link in the pilot, while the sound-mode block keeps its shortcut hidden because this backend presents the sound mode on the Overview itself and does not fill that page. The sidebar's SOUND and DEVICE sections are the release window's own rule (`desktop/src/view.rs`, `sound_section`/`device_section`, #358): SOUND holds Sound mode, Equalizer, Sound and effects and Quick presets, and DEVICE holds the remaining filled groups, so both entries present one navigation for the same device. The UIA scenario starts on an empty profile library, so it checks the Customize links of the always-present blocks; the migrated-library test (`pilot::app_wiring::tests::the_overview_shortcuts_follow_the_pages_the_pilot_fills`) asserts the quick-presets block's "All presets" link. The UIA scenario drives the Sound and effects page and checks its LDAC row as the page marker; the shared read-only value+reason a one-earbud state shows is covered headlessly (`pilot::tests::an_a3954_with_one_earbud_refuses_an_ldac_write_before_a_frame`), because the UIA opener has no one-earbud seam and its recorded virtual device always reports both earbuds.

Use the epic decisions to identify the intended migration stage and required evidence. [Migration roadmap](https://github.com/SckraT/OpenSCL4/issues/134) · [Session contract](https://github.com/SckraT/OpenSCL4/issues/137#issuecomment-7133425212) · [Model parity criteria](https://github.com/SckraT/OpenSCL4/issues/141#issuecomment-7134509776)

The command line still stores its saved devices in the legacy `openscq30` sqlite database; set `OPENSCQ30_DATABASE_PATH` to an isolated database when testing. The device-selection and settings commands no longer read settings through the former protocol layer: a saved model is mapped to its modular driver, and the session reports an unrecognized identity or state as a read-only error instead of falling back. The desktop client keeps its own data directory.

The public `openscl4` command runs this command line for every argument list: without arguments it opens the desktop window, and a subcommand such as `openscl4 pilot` or `openscl4 device` runs the same code as the headless `openscl4-cli` binary, which names itself `openscl4-cli` in its help and version. The `cargo run --locked -p openscq30-cli -- ...` commands below build and run that headless binary, so CI exercises the command line without a graphics dependency.

Run the read-only CLI pilot to start a virtual Liberty 4 Pro through the new core.

```sh
cargo run --locked -p openscq30-cli -- pilot
```

The command prints the confirmed model, firmware, battery levels and sound mode as JSON after closing the link.
For the Liberty 4 Pro it also reports the case firmware, TWS status, equalizer, auto power off, case features, spatial audio, sound leak compensation, Easy Chat and its wait time, atmospheric pressure, case language, dual-connections flag, ambient sound mode cycle, high-volume limiter and refresh rate, low battery prompt, wearing detection, LDAC and the masked peer list decoded from the measured state.
Pass `--cycle-mode` after `pilot` to switch between normal and noise canceling modes, then restore the original mode and position.
The JSON includes the separately confirmed `changed` and `restored` results. A failed change still triggers an attempt to restore the initial mode and the report records both outcomes.

Pass `--cycle-settings` after `pilot` with both Liberty 4 Pro earbuds connected and a confirmed EQ curve. Keep both earbuds connected throughout the cycle. It writes and restores 16 settings, including the case toggle, spatial audio and tracking, a button action, multipoint, sound leak compensation, auto power off, case language, Easy Chat and its wait time, ambient sound mode cycle, both parts of the high-volume limiter, low battery prompt, wearing detection and LDAC.
Each step uses read-back. The JSON includes the last confirmed state and the `settingsCycle` results. The gesture step targets the original TWS half. If a fresh read finds a different or unknown TWS state, the session refuses that gesture write. After an unconfirmed change the pilot attempts restoration and stops at that setting. A nonzero exit and `restoreError` mean restoration needs manual inspection before another write. The reserved upper bits of the legacy ambient-cycle byte are outside the transferred setting and are not restored by this cycle. Run each write cycle in a separate invocation.

To read the virtual Space One Pro, run:

```sh
cargo run --locked -p openscq30-cli -- pilot --mock-model A3062
```

The A3062 pilot reports one device battery and firmware. The session can identify
it from the state response if the separate identity probe is unavailable. Add
`--cycle-mode` to change the mode and restore the original. Each result comes
from a fresh state response. The JSON reports the mode without a scale position.
A state that reports multipoint enabled is followed by the captured `0B 01` peer
read before the session becomes writable; the snapshot publishes only each
peer's connection state in device order. Names are dropped while decoding and
the six address bytes stay internal for the peer commands. Diagnostics keep only
the frame metadata of that response, never its payload, and mask the address of
an outbound `0B 81`/`0B 82`/`0B 83` body. A forget is reported only after a fresh
`0B 01` read confirms the remaining peer identities; an acknowledgement is not
confirmation. Connect and disconnect use an opaque peer identity, decide no-ops
and the two-connected limit from a fresh list, and confirm the same identity from
another complete list within one four-second budget that includes transport
sends. A new poll follows a complete response. An incomplete list that times
out leaves peer reads unavailable until the link is reopened because list
pages carry no request ID.

For the reversible peer cycle, first read the `dualConnectionsPeers` flags, then
pass the zero-based position of a disconnected test source explicitly:

```sh
cargo run --locked -p openscq30-cli -- pilot --mock-model A3062 --cycle-peers --peer-index 1
```

The pilot attempts the restore even if connect cannot be confirmed and prints
the JSON report before returning a close or restore error. Success requires
both action frames and their read-backs. `restored: true` needs a confirmed
restore disconnect frame: if the restore pre-read already finds the source
disconnected, no frame is sent, so the JSON reports `restored: false` with a
`restoreError` and the command exits nonzero. If the source connected
independently before the first frame, the pilot leaves it connected and reports
`restored: null`. A failed pre-read keeps the last confirmed peer list, so its
flags and identities stay published. A confirmed `0B 84` toggle drops the peer
list, and enabling refreshes it when list reads are available.

The Liberty 4 Pro accepts the same explicit peer cycle. For hardware acceptance,
prepare exactly two remembered sources: the connected controller and the
disconnected test source. Run a read-only pilot and continue only if
`dualConnectionsPeers` is `[true, false]`. Use `--peer-index 1`. Do not connect that source
manually during the cycle: the pilot itself must change and restore its flag. The
virtual scenario starts with one connected peer and a disconnected peer at index 2:

```sh
cargo run --locked -p openscq30-cli -- pilot --mock-scenario one-connected-peer --cycle-peers --peer-index 2
```

A successful A3954 cycle reports the selected peer as false → true → false and
`restored: true`. As with the A3062, an unconfirmed change still triggers a
disconnect-back attempt and the JSON is printed before a nonzero exit. Do not run
another write cycle after a restore error until the original state is checked by
a read-only pilot run or the Soundcore app.

The A3028 and A3029 pilots use the same driver and are discovered from their
state response because no identity response is recorded for the family. Both
report firmware 02.30, one device battery and normal mode from the reference
state in [`core/data`](../core/data/README.md#a3028-and-a3029-state-reference).
Add `--cycle-mode` to write the reference Normal → ANC Transport → Normal
sequence, each confirmed by a new state response.

```sh
cargo run --locked -p openscq30-cli -- pilot --mock-model A3028
cargo run --locked -p openscq30-cli -- pilot --mock-model A3029
```

The C30i, AeroClip, V20i and C50i pilots read the paired reference states in
[`core/data`](../core/data/README.md#a3330-a3388-a3876-and-d1101-paired-state-references).
They report both earbud batteries, the case battery where the model has one,
the two firmware versions, the TWS side, the decoded equalizer and the
model-specific flags: touch tone and low battery prompt for the C30i and
AeroClip; lights, volume balance, voice prompt, auto power off and gaming mode
for the V20i; LDAC, button controls and auto power off for the C50i. When the
measured state enables multipoint, the session reads the conditional `0B 01`
pages and the pilot reports the derived masked list as `dualConnectionsPeers`;
a disabled flag starts no read. The session (exercised by the family parity
tests) also writes the C30i call-button table (`04 87`), the touch-tone (`01
83`), low battery prompt (`10 82`) and V20i voice prompt (`01 90`) flags, and
the multipoint flag and peer actions, each confirmed by a fresh state response
or a fresh complete peer list. Add
`--cycle-mode` on the V20i to switch gaming mode and restore it, each result
confirmed by a fresh state response. The other three have no writable mode in
the pilot and report the state only. The virtual C30i also reports
`tws.connected` as `null` when the measured TWS byte is outside the values the
state parser accepts, so an unmeasured byte is not shown as a confirmed
disconnection.

```sh
cargo run --locked -p openscq30-cli -- pilot --mock-model A3330
cargo run --locked -p openscq30-cli -- pilot --mock-model A3388
cargo run --locked -p openscq30-cli -- pilot --mock-model A3876 --cycle-mode
cargo run --locked -p openscq30-cli -- pilot --mock-model D1101
cargo run --locked -p openscq30-cli -- pilot --mock-scenario unknown-tws
```

The separate-identity TWS family (A3909, A3926, A3930, A3951) reads its state
with `01 01` and its two firmware versions and serial with a separate `01 05`
identity response. The state body has no serial, so the session selects the model
from the identity response and keeps the firmware versions from it. The A3930 and
A3951 also read the LDAC flag with `01 7F` before the state read; the confirmed
snapshot reports the flag and the pilot prints it. The A3951 writes that flag
with `01 FF`: the dedicated `01 7F` reply and a fresh `01 01` snapshot must both
confirm it, and the write is read-only while the state reports one earbud. The
A3951 also writes its touch-tone (`01 83`) and wearing-detection (`01 81`) flags
and reports the side tone at body offset 81 read-only; enabling a disabled button
sends the legacy `04 81` + `04 83` two-frame sequence as one command. The
fixtures and their masking are recorded in
[`core/data`](../core/data/README.md#separate-identity-tws-reference).

```sh
cargo run --locked -p openscq30-cli -- pilot --mock-model A3909
cargo run --locked -p openscq30-cli -- pilot --mock-model A3926
cargo run --locked -p openscq30-cli -- pilot --mock-model A3930
cargo run --locked -p openscq30-cli -- pilot --mock-model A3951
```

Add `--cycle-mode` for the A3930 (normal ↔ transparency) and the A3951 (normal ↔
noise canceling); each result comes from a fresh state response. Add
`--cycle-settings` for the A3951 to change and restore its touch tone, wearing
detection, LDAC flag and one button action; each
write is confirmed by a fresh state response and LDAC also by the targeted
`01 7F` read. The acknowledgement-only `04 82` reset is never part of the cycle
and needs the explicit `--reset-buttons` invocation. The A3909 and A3926 drivers
do not register sound modes, so their
pilots are read-only. The family
equalizer writes use the basic hear-id variant for the A3926 and the custom
hear-id variant for the A3930 and A3951; both are gated on the TWS status, as in
the legacy `*_tws` modules, and confirmed only when both state channels match.
The A3909 session confirms a factory EQ preset by ID from a fresh state
response. A custom eight-band curve queued as a quick preset uses the legacy
`02 81 FE FE` body and returns `Accepted` on an attributable ACK. The known
state format reports only the preset ID. The session tests cover both writes
through virtual transport. [A3909 references](../core/data/README.md#separate-identity-tws-reference)

The Space One and Space Q45 pilots are also discovered from their state
response because no identity response is recorded for the single-peer family.
The A3035 reports firmware 06.87 and one 100% device battery, the A3040 reports
firmware 02.34 and one 60% device battery, both from the reference state in
[`core/data`](../core/data/README.md#a3035-and-a3040-state-reference). Both
report noise canceling as the current mode. The A3040 reference enables
multipoint, so its pilot also reads the fixed `0B 01` pages and reports the
published connection flags as `dualConnectionsPeers`. Add `--cycle-mode` to
write Normal and restore NoiseCanceling, each confirmed by a fresh state
response.

```sh
cargo run --locked -p openscq30-cli -- pilot --mock-model A3035
cargo run --locked -p openscq30-cli -- pilot --mock-model A3040
```

The Q20i (A3004), Q11i (A3005) and Life 2 Neo (A3033) pilots read the reference
states in [`core/data`](../core/data/README.md#a3004-a3005-and-a3033-state-references).
The Q20i reports firmware 00.26, one device battery at 80% and noise canceling;
add `--cycle-mode` to switch it to normal and back. The Q11i reports firmware
01.21, 80% and the dual-connections flag. The Life 2 Neo reports firmware 01.21,
80% and the wearing-detection flag. Every write is confirmed by a fresh state
response.

```sh
cargo run --locked -p openscq30-cli -- pilot --mock-model A3004
cargo run --locked -p openscq30-cli -- pilot --mock-model A3005
cargo run --locked -p openscq30-cli -- pilot --mock-model A3033
```

The A3936, A3952 and A3968 pilots read the recorded legacy layouts from
[`core/data`](../core/data/README.md#a3936-a3952-and-a3968-state-references):
both earbud batteries, the charging case, both firmware versions, the ambient
sound mode, TWS status, the ambient sound mode cycle, both equalizer curves, the
auto power off value and, for A3936, gaming mode. It is discovered from the
state response because no identity response is recorded for the family. Add
`--cycle-mode` to change and restore a mode confirmed by a fresh state response:
A3936 toggles gaming mode, A3952 and A3968 cycle the ambient sound mode.

```sh
cargo run --locked -p openscq30-cli -- pilot --mock-model A3936
cargo run --locked -p openscq30-cli -- pilot --mock-model A3952
cargo run --locked -p openscq30-cli -- pilot --mock-model A3968
```

The A3931 and A3935 pilots use the shared Life Dot 2 NC driver and are selected
by the separate `01 05` identity response, then read the shared `01 01` state.
The identity response selects the public code by its serial and supplies the two
firmware versions; the state itself carries neither. Both report the two earbud
batteries and the ambient sound mode from the reference state in
[`core/data`](../core/data/README.md#a3931-and-a3935-state-reference). Add
`--cycle-mode` to write the reference Noise Canceling → Normal → Noise Canceling
sequence, each confirmed by a new state response. The state's TWS flag gates the
equalizer write, and both `02 83` channels must report the requested curve before
the write is confirmed. The session also writes one button action (`04 81`, the
changed TWS half confirmed by a read-back), the `01 83` touch-tone flag and the
acknowledgement-only `04 82` reset, of which the reset is available only through
the explicit `--reset-buttons` invocation. Enabling a button the state reports
disabled sends the legacy two-frame sequence — `04 81` with the action, then
`04 83` with the enabled flag — as one command, and a fresh read-back must
report both. The reference state reports every button disabled; the legacy
registration has no reversible one-command disable, so `--cycle-settings`
reports that button as unavailable and leaves it unchanged.

```sh
cargo run --locked -p openscq30-cli -- pilot --mock-model A3931
cargo run --locked -p openscq30-cli -- pilot --mock-model A3935
```

Add `--cycle-settings` to change and restore the touch tone and one button
action; each write is confirmed by a fresh state response, and the reference
state's disabled buttons leave the button step reported as unavailable.

The A3933 and A3939 pilots use the shared Life Note 3 driver and are discovered
from the serial in their `01 01` state. Both report the two earbud batteries, the
case level, firmware and gaming mode from the reference state in
[`core/data`](../core/data/README.md#a3933-and-a3939-state-reference). Add
`--cycle-mode` to switch gaming mode and restore the original value; each result
requires a fresh state response. The state's TWS flag gates the equalizer write,
and both `02 81` channels must report the requested curve before the write is
confirmed. The session also writes one button action (`04 81`), enabling a
disabled button with the legacy `04 81` + `04 83` two-frame sequence as one
command, the `01 83` touch-tone and `01 81` wearing-detection flags from the
optional extra fields, and the `06 82` ambient sound mode cycle. The
acknowledgement-only `04 82` reset remains available through the explicit
`--reset-buttons` invocation, never the settings cycle. The 122-byte state
without the extra fields refuses the flag writes before the frame but keeps the
cycle writable.

```sh
cargo run --locked -p openscq30-cli -- pilot --mock-model A3933
cargo run --locked -p openscq30-cli -- pilot --mock-model A3939
```

Add `--cycle-settings` to change and restore the touch tone and one button
action, each confirmed by a fresh state response.

The A3027 (Life Q35) and A3030 (Life Tune Pro) pilots share one driver and are
also discovered from their state response because no identity response is
recorded for the pair. Both report firmware 01.20, one device battery, normal
mode and the wearing-detection flag from the synthetic reference state in
[`core/data`](../core/data/README.md#a3027-and-a3030-state-reference). Add
`--cycle-mode` to write the Normal → Noise Canceling → Normal sequence, each
confirmed by a new state response.

```sh
cargo run --locked -p openscq30-cli -- pilot --mock-model A3027
cargo run --locked -p openscq30-cli -- pilot --mock-model A3030
```

The A3031 (Vortex) pilot reads its firmware versions and serial with the separate
`01 05` identity command and then reads `01 01` for the TWS status, both earbud
batteries, equalizer, sound modes, the leading earbud, the touch tone and auto
power off. The equalizer stays unavailable while TWS reports a disconnected
earbud. Add `--cycle-mode` to write and restore the ambient mode; each result
comes from a fresh state response. Add `--cycle-settings` to write and restore
the touch tone; the legacy driver registers no button setting, so the pilot does
not offer button actions or the reset. The identity comes from
[`core/data`](../core/data/README.md#a3031-identity-and-state).

```sh
cargo run --locked -p openscq30-cli -- pilot --mock-model A3031
```

The Sleep A30 pilot reads a captured D1301 sleep state: both earbud batteries,
both firmware versions, the listening mode, the noise canceling flag and the
post-sleep audio action in
[`core/data`](../core/data/README.md#d1301-sleep-states). Add `--cycle-mode` to
switch the post-sleep audio action and restore it; each result comes from a fresh
state response.

The modular session also reads the auto-stop timer (`15 03`) and the alarm list
(`14 01`) as separate typed operations, writes the timer with the timer body of
`15 85`, and rewrites alarms with `14 81`/`14 82`, confirming each write with a
fresh targeted read. An alarm list beyond the five-record limit or with ids that
are not sequential is rejected with a typed error instead of being published or
rewritten. See
[`d1301_sleep.rs`](../core/crates/session/tests/d1301_sleep.rs).

```sh
cargo run --locked -p openscq30-cli -- pilot --mock-model D1301
```

The P31i and R60i NC pilots use the same legacy driver. Both devices report the
same state serial: its four-digit model number is `1202` for the whole family.
The session selects the public code from the recorded Soundcore RFCOMM service
UUID, which the Windows and BlueZ transports read during discovery; the virtual
pilot passes the recorded value for `--mock-model`. Without that connection
metadata, or with a UUID outside the two recorded values, the family is reported
as ambiguous and the session stays read-only instead of guessing a public code.
Both fixtures report two earbud batteries, the charging case, both firmware
versions, the noise-canceling mode, spatial audio and auto power off. The
equalizer is available only while the state confirms that both earbuds are
connected (`Some(true)`); a disconnected or unrecognized TWS status keeps it
unavailable, and a write is confirmed only when a fresh state reports the
requested curve on both channel blocks. Disabling spatial audio follows the
legacy equalizer reset and preserves the reported HearID fields, while a disable
that also changes the mode is rejected as a typed error because the legacy path
needs two separate writes. Add `--cycle-mode` to write the Normal → ANC →
Normal sequence, each confirmed by a fresh state response. The pilot JSON also
reports the multipoint flag, the masked peer list, LDAC, touch tone, the low
battery prompt and the high-volume limiter. The peer list carries only each
peer's connection state in device order; a position is the opaque identifier,
and addresses and names are never published. LDAC is confirmed by the dedicated
`01 7f` read and the `01 01` snapshot must agree; the limiter is written as two
separate session commands (`20 82` then `20 81`), each confirmed by a fresh state
read.

```sh
cargo run --locked -p openscq30-cli -- pilot --mock-model D1202
cargo run --locked -p openscq30-cli -- pilot --mock-model D1202C
```

The P20i pilot reports both earbud batteries, firmware versions, gaming mode and
the settings that the acceptance run compares across sessions: `twsStatus`
(`connected` and `host`), `equalizer` (`presetId` and `bands`), `touchTone` and
both TWS halves of every button entry in `buttonActions`. Add `--cycle-mode` to
switch gaming mode and restore its original value. Each result requires a fresh
state response.
Add `--cycle-settings` to switch and restore the equalizer preset when TWS
permits it, the host earbud's single-press action and the touch tone. The pilot
checks that it can write back the reported preset and curve before changing
settings. With one earbud it skips the EQ step and targets the host's independent
action in the disconnected TWS half. An unknown host leaves the gesture step
unavailable, and the session refuses a one-earbud gesture whose fresh state
reports a different host.
The gesture change and restore both require the original TWS state in the
fresh read. If a change fails, the pilot attempts restoration, prints both
outcomes and stops before the next setting.
Use `--reset-buttons` in a separate invocation after explicitly agreeing to reset
gestures to device defaults. The flag is available for every model that registers
the reset action; `--cycle-settings` never performs the irreversible reset. The
JSON reports `Accepted` after the device ACK and is printed even if closing the
link fails.

```sh
cargo run --locked -p openscq30-cli -- pilot --mock-model A3949
```

The A3944, A3945, A3948 and A3959 pilots are discovered from their state
responses because no identity response is recorded for the family. The A3944,
A3945 and A3948 states report both earbud batteries, the two firmware versions
and the equalizer curve; A3945 also reports its case battery and two separate
equalizer channels, of which the pilot exposes the first while both confirm a
write. The A3959 state reports the two batteries on a ten-step scale, the sound
mode, auto power off, the equalizer curve and the gaming-mode flag. The flag
exists only when both firmware versions are at least 01.60, so `--cycle-mode`
switches gaming mode for A3959 above the boundary and falls back to the
ambient-mode cycle below it. A3945 cycles its gaming mode, and A3944 and A3948
reject `--cycle-mode` because their layouts carry no sound or gaming mode. The
session keeps the button actions, the ACK-confirmed button reset and the touch
tone of A3945, A3948 and A3959 available in its API; the A3945 button
registration is the enabled-flag variant, so enabling a disabled button sends
`04 81` and then `04 83` as one command confirmed by a fresh read-back, while a
one-command disable is refused because the legacy registration disables only
through the paired side. Its wearing-detection flag is written with `01 81` and
confirmed by a state read.
The A3944 and A3948 button registrations set `ignore_enabled_flag`, so their
writes are admitted and confirmed by the action nibble alone; a button whose
changed half reports the `0xF` disabled action is refused before the frame.
The session also writes the five single-command sound-mode sub-fields of A3959
and refuses a change that needs the ordered legacy migration with a typed error
naming the missing step.
The virtual states and the golden write frames are described in
[`core/data`](../core/data/README.md#a3944-a3945-a3948-and-a3959-state-reference).

The Liberty 4 (A3953) and Liberty 5 (A3957) pilots use masked legacy captures.
`--cycle-settings` changes and restores twelve model-specific settings per model,
including the common flags, LDAC, gestures and multipoint; A3953 also cycles
spatial audio and press sensitivity, while A3957 cycles touch tone, sound-leak
compensation and both volume-limit fields. `--mock-scenario multipoint
--cycle-peers --peer-index 2` connects and disconnects one explicitly selected
synthetic peer and verifies its restoration from fresh complete lists. The reset
operation is `Accepted` only after its acknowledgement, not `Applied`, and is
performed only by the explicit `--reset-buttons` invocation, never by
`--cycle-settings`. The A3957 session also supports ordered seven-byte `06 81`
submode writes. Each write step requires an ACK, and the final writable controls
must match a fresh read-back. If the requested controls already match, the
pre-read confirms them without a write. The wind detector can change
independently, while a control byte outside its documented range refuses the
migration before any frame instead of being replaced by a default.

The gesture cycle uses the TWS half selected by the initial state for both
writes. If TWS changes before restoration, the pilot reports `restoreError`
and leaves the other half untouched. Only the `multipoint` mock scenario
accepts an explicit `--mock-model`.

`--cycle-mode` switches and restores the A3953 ambient mode or A3957 gaming mode.
Both models preserve the existing EQ/HearID behavior: an equalizer write requires
both stereo channels in the read-back and is unavailable while the earbuds are
not paired. A3953 spatial-audio and press-sensitivity writes retain their fresh
state confirmation. These are virtual-transport and independent replay checks;
neither model has passed physical hardware acceptance.

```sh
cargo run --locked -p openscq30-cli -- pilot --mock-model A3944
cargo run --locked -p openscq30-cli -- pilot --mock-model A3945
cargo run --locked -p openscq30-cli -- pilot --mock-model A3948
cargo run --locked -p openscq30-cli -- pilot --mock-model A3953
cargo run --locked -p openscq30-cli -- pilot --mock-model A3957
cargo run --locked -p openscq30-cli -- pilot --mock-model A3959
```

An unrecognized identity or a registered model with an incompatible state
switch the pilot to a read-only result. An identity naming no registered model
sends only the verified identity read; a registered model with an incompatible
state uses the verified identity and state reads. Settings writes and
`--cycle-mode` are rejected before reaching the transport, and the JSON reports
safe metadata without raw identifiers.

```sh
cargo run --locked -p openscq30-cli -- pilot --mock-scenario unknown-identity
cargo run --locked -p openscq30-cli -- pilot --mock-scenario incompatible-state
```

The Motion+ pilot reads the A3116 state from frames without a trailing checksum.
The session first tries the checksummed framing and retries the same connection
without a checksum when the measured state does not arrive. The JSON reports the
charging flag, device battery, firmware 38.39, volume, nine-band equalizer,
auto power off and the targeted voice prompt flag from the reference in
[`core/data`](../core/data/README.md#a3116-state-and-voice-prompt-reference).

```sh
cargo run --locked -p openscq30-cli -- pilot --mock-model A3116
```

On Windows and Linux, select a connected Liberty 4 Pro by its name in Bluetooth settings to run the same pilot over RFCOMM. Linux uses BlueZ on the system D-Bus.

```sh
cargo run --locked -p openscq30-cli -- pilot --bluetooth "soundcore Liberty 4 Pro"
```

Start with the read-only run. Add `--cycle-mode` to test the writes once the read-only run succeeds.
Add `--cycle-settings` to exercise the transferred Liberty 4 Pro settings and restore them; it writes each setting and confirms the result from a fresh state response.
A hardware run uses a separate connection to the device. Close any other app that holds a Soundcore control connection before starting it.

The Linux CI job also uploads `openscl4-cli-a3954-pilot-linux-x86_64`, built on Ubuntu 24.04. Extract its archive and run `./openscl4-cli pilot --bluetooth "soundcore Liberty 4 Pro"`. Add `--cycle-mode` for the write check.

### CLI settings contract

`openscl4 device` reads and writes one saved device through the modular session. The saved sqlite record provides the model, the address and whether the device is a demonstration device; the connection, the confirmed state and every write come from `SessionHandle`, the same session the pilot uses. A demonstration device is served by that model's virtual responder, so the whole flow runs headless on Windows and Linux.

```sh
cargo run --locked -p openscq30-cli -- paired-devices add --mac-address 00:00:00:00:00:00 --model SoundcoreA3954 --demo
cargo run --locked -p openscq30-cli -- device --mac-address 00:00:00:00:00:00 list-settings --json
cargo run --locked -p openscq30-cli -- device --mac-address 00:00:00:00:00:00 setting \
  --set wearingDetection=true --get wearingDetection \
  --set wearingDetection=false --get wearingDetection
```

- `list-settings --json` keeps the category and setting envelope: a `categoryId` and, per setting, a `settingId` with its `type` and `setting` parameters. `--no-categories` and `--no-extended-info` keep their shapes. A setting is listed only while the confirmed state reports it and the session exposes a command for it, so the list follows the measured device instead of a cached client copy. A TWS state that does not permit a write (for example an equalizer with one earbud disconnected) removes that setting.
- `setting --json` keeps the array of `{settingId, value: {type, value}}` entries. Write results go to stderr, so stdout remains valid JSON. Text mode keeps the outcome lines followed by the value table.
- `ambientSoundMode` on the A3954 keeps the legacy remembered strength: a mode change restores the strength the confirmed state reported for the target mode (noise canceling at slider position 7-11, transparency at 1-5, normal at 6), so selecting the reported mode again keeps its position and a noise-canceling -> normal -> noise-canceling cycle returns to the original position. The strengths are remembered for one invocation from confirmed snapshots only, so an unconfirmed write never replaces them, and a mode the run has not seen yet starts at the legacy minimum (noise canceling position 7, transparency position 5). The same strength is what `manualNoiseCanceling` and `manualTransparency` expose: each is listed only while its mode is the confirmed one, uses the legacy 1-5 range (`position - 6` for noise canceling, `6 - position` for transparency) and is written as the matching slider position of the current mode. The fresh pre-read must still report that mode, or the session refuses the write before sending the slider command. The run takes the session's last confirmed snapshot after each write, including a mismatching read-back or a fresh pre-read before link loss.
- Exit code 0 means every requested write applied and every read succeeded; a failed operation exits 1. An unsupported setting is refused before any frame and reported as unsupported, and the refusal stops the following operations so no later write is sent, like the former command layer. The CLI reports a refusal at admission or fresh pre-read as rejected before transmission. On A3909, a timed-out acknowledgement for a custom EQ curve leaves that write unconfirmed. The CLI reports a subsequent custom EQ write blocked by acknowledgement ambiguity as rejected before transmission. A write the device did not confirm carries the session's typed error, including `Unconfirmed` after a link is lost between the write and its read-back. A write that only the device acknowledgement confirms (an A3909 custom curve, a button reset) is reported as `accepted (acknowledged)` and never echoes a value the state does not report; `Applied` always means a fresh read-back matched the request.
- Against the former contract examples the envelope, option codes, value types, table columns and exit codes are unchanged. The content now comes from the confirmed session state. Factory equalizer presets of every model whose legacy registration names a table (the shared twenty-two-entry table and its type-2 variant, the per-model tables, the Motion+ six-entry table with its `0x0f` custom marker and whole-decibel `-6` to `6` curve, and the A3949/A3909 tables), per-button actions for the layouts the session exposes, the D1301 alarm and auto-stop timer entries, and local equalizer profiles with their import/export keep their legacy setting ids. The restored surface also includes the A3035/A3040/A3062 `doublePress` action, the A3330 call-button ids (`leftDoublePressDuringCall`, `rightDoublePressDuringCall`, `leftLongPressDuringCall`, `rightLongPressDuringCall`), the A3936/A3952/A3968 per-button ids, the A3876 colorful-light ids (`lightsEnabled`, `lightsBrightness`, `autoLightsOffMinutes`, `lightsColor`, `lightsMode`), the A3959 sound-mode automation (`noiseCancelingMode` with the legacy `Manual`/`Adaptive`/`MultiScene` names, `multiSceneNoiseCanceling` with `Transport`/`Outdoor`/`Indoor`) and its ANC fields (`manualNoiseCanceling` from 1 to 5, `windNoiseSuppression`, the read-only `windNoiseDetected`, the read-only `adaptiveNoiseCanceling` information `{n}/5` and `adaptiveNoiseCancelingSensitivityLevel` from 0 to 10). This revision adds the A3954 manual strengths (`manualNoiseCanceling` and `manualTransparency`), the D1301 sleep prompts (`autoPowerOffPrompt`, `listeningModePrompt`, `noiseCancelingPrompt`, `incomingCallsDuringBluetoothMode`) and the decoded extended sound-mode sub-modes of the A3947 and A3955 (`noiseCancelingMode`, `transparencyMode`, the A3947 `transportationMode` and `environmentDetection`, the A3955 `multiSceneNoiseCanceling`, and their read-only `adaptiveNoiseCanceling` - the A3947 keeps the `{n}/5` form and the A3955 reports the legacy `Weak`/`Moderate`/`Strong` names).
- D1301 exposes `autoSwitchOnceAsleep` as one setting with `KeepAudio`, `PauseAudio` and `PlayLocalAudio`. The two enabled choices confirm the enable flag before changing the post-sleep action. `KeepAudio` disables the feature and retains the action. Selecting the current value still requires a fresh read on a live session. If the confirmed flag changed and the action fails, the CLI reports partial application, the last confirmed choice and the failure of the action. A confirmed alarm list with five records no longer offers `createAlarm` (the shared catalog returns no row and the CLI refuses the write before a frame); an unrecognized timer enable byte exposes neither `autoStopTimer` nor `autoStopTimerDuration`.
- The D1301 alarm repeat days are a multi-select in the shared catalog. `openscl4 device --set alarm1Repeat=Sunday,Monday` writes them through `SetAlarm` like any other alarm field; the closed desktop pilot shows the confirmed days as an information row, because its settings-row model has no multi-select control. That is a declared pilot limitation for this milestone, stated in `desktop/src/pilot/app_settings.rs` and `lib/src/client/catalog.rs`, not a dropped setting.
- A3957 and A3936/A3952/A3968 expose the confirmed ANC mode, manual strength, transparency sub-mode and wind suppression. The A3957 keeps a 1-5 strength range and the `Plane`/`Car` transportation choices. If the device reports `Adaptive`, the catalog shows it as the current ANC mode with `Manual` and `Transportation` available for writes. The dual-battery models use the `Weak`/`Moderate`/`Strong` selector and report the adaptive level as `LowNoise`/`MediumNoise`/`HighNoise`. Wind detection is read-only where the legacy driver exposes it.
- The remaining unexposed ids are refused as unsupported, and each has a concrete limitation. No session command or readable field exists for `customNoiseCanceling` (the A3951 separate-identity block is kept raw), and the protocol-debug `stateUpdatePacket`/`sendPacket` (raw-frame actions, unexposed by decision). The A3954 `airplaneMode`/`windNoiseSuppression` controls and the A3954/D1202/D1202C read-only `windNoiseDetected` row are published from the confirmed state: `SetAirplaneMode` and the extended sub-mode path confirm the writes, and the D1202/A3954 detection bits are decoded rather than assumed. Read-only information whose field a model does not report: the `adaptiveNoiseCanceling` level on the A3040 (its legacy registration decodes the byte but publishes no information entry; the A3035/A3062 and the D1202 family report it), `hostDevice`/`twsStatus` on a model whose state or legacy registration does not carry them, `isCharging` on a pair that reports the per-earbud flags (`isChargingLeft`/`isChargingRight`) instead of one battery flag, and the shared information ids whose measured or reference state reports no confirmed value (the battery levels where a side is absent, the A3931/A3935 per-button ids and the A3035/A3040/A3062/A3330/A3388/D1101 flag ids whose reference state reports no confirmed value; the D1301 flags are reported and writable). The custom-curve write stays unavailable where the legacy registration has no custom marker (the A3949; its curve stays readable and local profile import/export keeps working). The A3951 sub-mode selects stay unexposed: its separate-identity block echoes the values but its legacy registration has no selection command, so the catalog cannot confirm a write. The managed sound-mode blocks of the A3035/A3040/A3062 (packed controls) and the D1202/D1202C family (seven-byte block) are decoded as writable settings: the manual and adaptive noise-canceling levels, the transparency strength, the noise-canceling and transparency sub-modes, the multi-scene choice, wind suppression, the D1202 real-time adaptive flag and its spatial-audio mode are published by the shared catalog and written with the state's own `06 81` control frame. Reserved identifiers stay unexposed by decision: `serialNumber`, `caseSerialNumber`, the per-earbud `batteryLevel`/`isCharging` of the split-battery models, and `dualConnectionsDevices`, because the peer list publishes Bluetooth addresses.
- Saved equalizer profiles are keyed by the confirmed model mapped to its legacy storage code, not by the saved record: a discovered D1202C service UUID over a saved D1202 record reads and writes the D1202C profiles and cannot see the D1202 ones. Only the commands that show or change profiles open the storage, so an unreadable profile row cannot break an unrelated command such as `--get ambientSoundMode`; a profile command reports the typed load error, and the session is still closed. Old saved curves of six or ten bands are normalized the way the legacy handler did it, truncated to the visible bands or padded with zeros, so both apply and match back to their profile name.
- The session and its transport are closed on every path, including read-only, failed and profile-storage failures. A new invocation opens a new connection and starts from a fresh confirmed read; a write interrupted by a disconnect is never replayed.
- Only the model and firmware are published. Serial numbers and Bluetooth addresses have no catalog entry, so they are refused like any other unsupported setting.
- `cargo test --locked -p openscq30-cli --test device` covers the virtual A3954 write and restore, the factory-preset and acknowledgement results, every model whose legacy registration names a factory table (the table list, the applied preset and its read-back, and the typed unconfirmed result where the responder does not apply the curve), the Motion+ preset and whole-decibel custom curve, the A3959 ANC sub-fields and sound-mode automation (including the read-only `adaptiveNoiseCanceling` refusal before any frame), the A3954 manual mode strengths, the D1301 prompt flags, the A3955 read-only adaptive information, the A3116 interval table, the D1301 alarm and timer commands, the saved-profile and import/export contract, the legacy six- and ten-band profile normalization, the corrupt-profile-row isolation, the A3035 double-press and A3330 call-button actions, the A3876 colorful lights, the dual-battery button ids, the unavailable-setting stop, the family setting differences (including the alarm ids being listed only for the model whose session reads the alarm list), the contract envelopes and the typed write results (including a lost link through the executor tests). The executor tests record the outbound frames and the received acknowledgements, so a refused setting cannot silently send the following write and a read-only refusal is distinguishable from a missing acknowledgement. They cover the A3954 same-mode re-selection, the remembered strengths across a full mode cycle (the legacy minima on a first transition), and the corrected unconfirmed-write regression on one connection: the device acknowledges the write, its fresh read-back reports a different mode and position, the run keeps that published snapshot, and the following real mode change restores the remembered strength from it (confirmed 10 -> failed write reporting 8 -> next selection uses 8). The executor also checks A3954 mode changes before a strength write, link loss after a fresh pre-read, the D1301 sleep-audio choices and partial failure, and the A3957 and dual-battery sub-mode values through the virtual transport. The catalog tests assert the legacy values of the extended A3947/A3955 sub-modes and the manual and prompt settings. The handler tests assert that an unrelated command never reads the profile storage and that a profile failure still closes the session.

## Desktop translations

The window's translatable text is the `@tr("…")` sources under `desktop/ui/`; the gettext documents in `desktop/translations/<language>/LC_MESSAGES/openscq30-desktop.po` translate them, and `cargo test -p openscq30-desktop --test translations` checks the result. Which languages a string needs is decided by the file it came from:

- static window text (pages, components, `strings.slint`, the tray) needs a non-empty translation in every language directory;
- the message catalog `desktop/ui/messages.slint` and the localization global `desktop/ui/components/localized.slint`, which carry the phrases and setting names the device model supplies (#317, #318), need only the Russian translation until both catalogs reach parity; the other languages fall back to the English source. A string that static text uses as well keeps the stricter rule.

Every entry present in a `.po` document is also checked for the source's placeholders and line breaks, the operating systems it names, its number of non-empty plural forms against the document's `Plural-Forms` header, and whether the window still uses it. A model-sourced catalog file is added to `CATALOG_FILES` in the test so its strings follow the Russian-only rule.

## Library translations

The library's messages are the `fl!` identifiers and the `#[translate]` variants, translated in `lib/i18n/<language>/openscq30-lib.ftl`. Fluent falls back to the `en` message when a language lacks one, so an incomplete catalog is invisible at runtime; `cargo test -p openscq30-lib --test i18n` makes the state of the catalogs explicit.

- **Completeness.** Every language defines no message `en` does not, and misses exactly the recorded number of messages in the test's `KNOWN_MISSING` table. The dedup plan's Ф5 names the largest gaps (`pl` translates 2 of the 303 `en` messages, `bn` 8, `fr` 33); the table pins the measured number for every language, so a new message without translations, a dropped translation or an extra identifier fails, and a closed gap fails until the number is lowered in the same change — the table never keeps room for a future gap. On `682dde797` the gaps are `pl` 301, `bn` 295, `fr` 270, `arz` 227, `ja` 180, `de` 167, `it` 136, `he` 124, `uk` 104, `ko` 69, `id` 68, `tr` 62, `pt-BR` 45, `es` 23 and `ru` 4 missing of 303.
- **Russian dictionary parity.** The library's `ru` dictionary and the window's `ru` gettext catalog both translate the model-supplied setting names. Every concept whose English text the two catalogs share (an `en` Fluent value that is also a `.po` `msgid`) must read the same in Russian; the five recorded divergences (`Podcast`, `Charging`, `Fixed`, `Breathing`, `Flash`) are listed in `KNOWN_DIFFERENT_WORDING`, and an exception whose divergence disappeared is reported as stale. On `682dde797` the catalogs shared 151 concepts; wave 1 added the two per-earbud charging labels (`Is Charging (Left)`/`Is Charging (Right)`) to both, so the test pinned 153. #427 added the three limiter refresh-rate labels (`Every reading`, `Every 10 seconds`, `Every minute`) to both dictionaries, so the test now pins 156. The plan set a floor of 103, and losing or adding a shared concept updates the number. The rule compares plain sentences: a shared concept with a placeholder or a plural gettext source is reported instead of compared, while the window catalog's own placeholders and plural forms stay covered by the desktop translations test above.

## Desktop UI kit

`desktop/ui/UI_KIT.md` is the normative contract for the Slint window: the theme tokens, the shared components, the
state each control declares to assistive technology, the responsive and content-scale rules, the three localization
sources, and the pages and dialogs the release window has. `desktop/ui/GUIDE.md` is the implementation procedure,
`desktop/ui/SOURCE.md` records what was adapted from the SoundcoreNext donor and what did not cross, and
`.agents/skills/use-openscl4-ui-kit/SKILL.md` is the agent workflow for a UI change. [UI kit contract](../desktop/ui/UI_KIT.md) · [Implementation guide](../desktop/ui/GUIDE.md) · [Source record](../desktop/ui/SOURCE.md) · [Agent skill](../.agents/skills/use-openscl4-ui-kit/SKILL.md)

## Checks

### Isolate the previous protocol

Run `bash scripts/check-modular-clients.sh` from the repository root on Linux. The `test-modular-clients` job uses the same command. It exports **HEAD** into a temporary directory without `lib/src/devices/`. Commit changes before testing them. The original checkout stays intact. The script needs Git, Bash, tar, Python 3 and the Desktop build prerequisites and D-Bus in [test.yml](../.github/workflows/test.yml).

The check inspects each dependency graph separately and forces the old feature in a negative probe. It runs the boundary scanner, strict Android parity, surface checks and the script suite including provenance. It then tests Desktop in a private D-Bus session, the library and standalone CLI including virtual settings JSON, and compares `list-models --json` with the README. No Bluetooth device or emulator is required.

`openscq30-lib` leaves `legacy-protocol` off by default. The shared catalog, settings, preset rules, discovery, translations, 1.x migration and storage are available in either build. Only Android requests the previous device registry, connection backends and session API. Both CLI entry points and Desktop build without it.

Cargo unifies features across selected packages. Check the library, CLI and Desktop separately from Android, even with `--no-default-features`:

```sh
cargo test --locked -p openscq30-lib --no-default-features
cargo test --locked -p openscq30-cli
cargo tree --locked -p openscq30-cli -e features -i openscq30-lib
cargo tree --locked -p openscq30-desktop -e features -i openscq30-lib
cargo tree --locked -p openscq30-android -e features -i openscq30-lib
cargo test --locked -p openscq30-lib --features legacy-protocol
```

Only the Android tree should show `legacy-protocol`. The last command includes the live comparison against the historical Android demo catalog. Keep it until the corresponding snapshots are the independent reference. Remove the Android opt-in in #528. After retiring the drivers in #529, remove the temporary feature and its build instructions in #530.

When #527 and #528 retire each adapter, add that client to the isolated graph and test commands with its platform prerequisites. In #530 retire the feature probe together with the flag. Keep the driver exclusion, boundary checks and separate client tests.

### Release clients

With the relevant host prerequisites installed, the current Rust-client suite is:

```sh
cargo test --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android
cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android --all-targets -- -D warnings
cargo fmt --all --check
python3 -m unittest discover -s scripts/tests -v
python3 scripts/model_parity_surfaces.py --report
python3 scripts/model_parity_android.py --report
```

The model parity surface gate prints the current gaps and readiness with `--report`; `--check` is the gate policy command and exits 1 until the matrix is green. [Parity surface gate](dedup-parity-gate.md)

The Android inventory is a separate matrix and gate. `python3 scripts/model_parity_android.py --report` prints the 40 models, 160 model rows, 34 application rows, 1131 covered capabilities, 87 shared-surface capability gaps (87 open at A0) and the strict blocking count; `--check` is the A0 completeness gate where tracked gaps with a declared ticket are allowed, and `--check --strict` is the A6 gate from #431 that blocks every gap and every open `capabilityGap` and accepts only `verified` or owner-approved `exception` rows and `resolved` capability gaps with evidence. The Desktop/CLI matrix and its 3403-row denominator are unchanged. [Android parity inventory](model-parity-android.md)

For modular core, transport, protocol fixture and CLI pilot changes, follow the core checks on Windows and Linux. For device writes and vendored skills, use the repository review rules. [Core and pilot checks](../.agents/skills/openscl4-checks/SKILL.md#2-full-core-and-pilot-gate) · [Review standards](agents/review-standards.md)

The lint workflow runs the Python checks for documentation, protocol fixtures, workflow rules and release tooling. The release workflow also runs them before packaging. The Linux test workflow runs the Rust, CLI pilot and CLI settings-command suites.

Install the pre-commit hook once per clone with `bash scripts/git-hooks/install.sh` (or `just install-hooks`); it serves every worktree of the clone and leaves other hooks in place. Before each commit it checks only the staged files: rustfmt for Rust, ktlint for Kotlin, Prettier for the Markdown that `just format-check` covers, shellcheck for shell scripts, and the Python suite when its inputs change. A tool that is not installed is reported and skipped, and CI still runs the full gate. Skip the hook once with `git commit --no-verify`.

On Windows use `python`; the release workflow runs the Rust library/desktop tests there and the library/desktop/Android host checks on Linux. The desktop single-instance test needs a D-Bus session bus on Linux: CI runs the tests under `dbus-run-session` and fails the test without one, while a local run without a bus skips it. Android JVM tests use `./gradlew testX86_64DebugUnitTest` from `android/` (or `gradlew.bat`); tests for the Gradle helpers in `android/buildSrc` use `./gradlew :buildSrc:test`. CI does not currently run Android instrumentation; those checks are manual. See [Android validation](android-interface.md#validation).

To check Linux-only desktop code from Windows before CI, `just desktop::check-linux` (or `bash scripts/check-desktop-linux.sh`) runs the desktop clippy and tests on Ubuntu 24.04 in Docker, the tests under `dbus-run-session` as in CI. The toolchain, crates and build stay in the `openscl4-desktop-linux` Docker volume, so only the first run builds everything; `docker volume rm openscl4-desktop-linux` clears it.

CI runs for pull requests and pushes to `master`. A concurrency group covers one workflow, event and branch. A newer run cancels older runs in the same group. Push, pull request and manual runs use separate groups. Rust, Windows and Android workflows use path filters. If a required workflow has no run for your commit, use the manual check steps. [CI dispatch](../.agents/skills/openscl4-checks/SKILL.md#6-ci-dispatch-when-local-checks-are-not-enough)

`cargo test --workspace` and `just test` also include legacy CLI/GUI targets. They are broader than the current release-client checks and may need legacy GUI dependencies. Most `just` recipes require bash; the current release entry point is Python and does not require `just`.

## Documentation and model catalog

`README.md.in` and `README.ru.md.in` are the sources of the prose in `README.md` and `README.ru.md`. Change the templates first. From the repository root, regenerate both catalogs and READMEs with:

```sh
bash scripts/generate-readme
```

This existing generator requires bash, Rust/Cargo, `jq`, `sd` and Prettier. It runs the headless `openscl4-cli` build of the command line (`cargo run -q --locked -p openscq30-cli --bin openscl4-cli -- list-models --json`), so it needs no Slint dependencies, removes the development-only model, substitutes `@SUPPORTED_DEVICES_TABLE@` in each template (with English or Russian column headers) and formats Markdown. Its input is this checkout's templates, not an upstream README download. On Windows use an environment with those tools, or update the four files and run the documentation consistency checks; the device table must still match the current enum and English model names.

The lightweight Python suite checks that each checked-in README matches its template and that both catalogs match the core model declarations. It also checks release scripts, how the release workflow hands the Linux packages to their checks, and that push, pull request and manual runs of one branch fall into different concurrency groups (see the CI rules above). Documentation CI runs it without rebuilding the apps.

Screenshots in `docs/images/` are not generated assets. The release screenshots are captures from the release packages; replace them when the interface or the shown version changes, and keep the version in the README caption. The closed pilot's committed evidence uses the same directory: `#272`'s AppWindow pilot evidence keeps its `appwindow-*` screenshots and `docs/evidence/272-app-check-<language>-{checks,uia}.txt` logs (the script writes its run to `.local/pilot-app-check/<language>/` by default, `-OutDir` overrides it), and the integration branch adds the `docs/images/integration-1.3-*.png` screenshots with `docs/evidence/integration-1.3-<language>-{checks,uia}.txt` for the pages, the device catalog's Add/Forget/Cancel actions, the local diagnostics export and the notification area (`#299`, `#301`). `#299`'s settings page keeps its own `docs/images/app-settings-*.png` screenshots with `docs/evidence/299-app-check-<language>-{checks,uia}.txt`, regenerated with the live language change and the home-screen editor fix, and the `integration-1.3-*` set is regenerated on the merged tree that carries both, so its checks and screenshots cover the settings page and its home-screen editor. `#304` re-ran the integrated scenario on the `#313` + `#304` integration tree `c70397351` (the final merge order is `#313` → `#304`; the `#304` branch is docs/evidence-only and the commit that adds this evidence changes no product or script file) and keeps its own `docs/evidence/304-app-check-<language>-{checks,uia}.txt` logs with the `docs/images/304-*.png` screenshots next to that earlier capture; the branch runs the script with `-EvidenceSet 304`, so the committed file names, the screenshots and the log's own `saved ...` lines agree; `docs/evidence/304-appwindow-coverage.md` records how the window covers all forty registered codes, which of that evidence is UIA, virtual-transport or owner-only, and which acceptance criteria stay with the platform owners, and `docs/evidence/304-gate-windows.txt` records the Windows gate of that revision. `#321`'s overview evidence comes from the shared script as well: its page-level hero/panel phase runs three times at application content scales 100/110/125 % inside `scripts/pilot-app-check.ps1`, and the branch runs it with `-EvidenceSet 321`, so `docs/evidence/321-app-check-<language>-{checks,uia}.txt` and the `docs/images/321-overview-<scale>-<language>.png` screenshots are reproducible from the committed script instead of coming from a local capture helper. `#320`'s diagnostics evidence is the same shared scenario: its phase drives the modular Settings row, the three probes, the review note, the archive save and its inspection, the prefilled issue URL and Copy logs in English and Russian, and the branch runs it with `-EvidenceSet 320`, so `docs/evidence/320-app-check-<language>-{checks,uia}.txt` and the `docs/images/320-*.png` screenshots belong to the revision the log names. The wave-1 integration re-ran the same scenario on the merged tree `1c998cf97607d46d365da081a1f2e014798b62c2` (merge order #316 → #317 → #321 → #318) with `-EvidenceSet wave1`, so `docs/evidence/wave1-app-check-<language>-{checks,uia}.txt` and the `docs/images/wave1-*.png` screenshots cover the input and accessibility states, the overview hero and panel, the message catalog and the localization catalogue together: 346 checks per language, exactly the union of the sets the revisions defined, and `docs/evidence/wave1-gate-windows.txt` records the Windows gate of that revision. The wave-2 integration re-ran the same scenario on the merged tree `ce2d4af40c5c8daf2337ee2c33d534364549b9f8` (merge order #319 → #333 → #322 → #320 → #323) with `-EvidenceSet wave2`, so `docs/evidence/wave2-app-check-<language>-{checks,uia}.txt` and the `docs/images/wave2-*.png` screenshots cover the messages migration, the overview grids and layout editor, and the diagnostics page together: 482 checks per language and 0 failures, the merged tree's whole set of checks after the required retirement of the About-panel export phase, and `docs/evidence/wave2-gate-windows.txt` with `docs/evidence/wave2-acceptance.md` record the Windows gate and that revision's acceptance map. `#346`'s release-window evidence runs the same script with `-ReleaseWindow`: it starts the window without arguments, uses the debug-only `OPENSCL4_PILOT_TEST_OPENER=virtual`, navigates through the sidebar and checks the shared Toggle, CheckRow, Segmented and Swatch controls' keyboard chain on the release window's Settings page and on a device page, so `docs/evidence/346-app-check-<language>-{checks,uia}.txt` and the `docs/images/346-*.png` screenshots come from the release path. The wave-3 integration re-ran the pilot scenario on the merged tree `1262187e5` (merge order #344 → #341 → #345 → #346 → #343 → #342) with `-EvidenceSet wave3`, so `docs/evidence/wave3-app-check-<language>-{checks,uia}.txt` and the `docs/images/wave3-*.png` screenshots cover the equalizer chart bounds, the content-scale layouts, the disabled-state accessibility, the breadcrumb, the device cards and the release-window keyboard chain together: 775 checks per language and 0 failures, the merged tree's whole set of checks after the six wave-3 changes; the release-window scenario of the same set wrote `docs/evidence/wave3-release-app-check-<language>-{checks,uia}.txt` from `-EvidenceSet wave3 -ReleaseWindow`, with the `docs/images/wave3-release-*.png` screenshots, 53 checks per language and 0 failures, and `docs/evidence/wave3-gate-windows.txt` with `docs/evidence/wave3-acceptance.md` record the Windows gate and that revision's acceptance map, including which per-ticket evidence predates the merged layouts and is not merged-tree evidence. The wave-4 integration re-ran the same two scenarios on the merged tree `f5176bb10` (merge order #358 → #354 → #355) with `-EvidenceSet wave4`, so `docs/evidence/wave4-app-check-<language>-{checks,uia}.txt` and the `docs/images/wave4-*.png` screenshots cover the one SOUND/DEVICE sidebar rule of both window entries (#358), the segmented focus ring at every content scale and in both themes in the release window and on the pilot's Settings page (#354) and the section pages with the Sound mode aside at 100/110/125 % and at the minimum window (#355) together: 828 checks per language and 0 failures; the release-window scenario of the same set wrote `docs/evidence/wave4-release-app-check-<language>-{checks,uia}.txt` from `-EvidenceSet wave4 -ReleaseWindow`, with the `docs/images/wave4-release-*.png` screenshots, 155 checks per language and 0 failures; the pilot's Settings pass wrote `docs/evidence/wave4-pilot-settings-app-check-<language>-{checks,uia}.txt` from `-PilotSettings`, with the `docs/images/wave4-settings-ring-*.png` screenshots, 24 checks per language; and `docs/evidence/wave4-gate-windows.txt` with `docs/evidence/wave4-acceptance.md` record the Windows gate and that revision's acceptance map, including the #356 card-to-scrollbar measurement on the merged tree (`docs/evidence/wave4-356-scrollbar-gap.md`) and which per-ticket evidence predates the merged layouts and is not merged-tree evidence. Regenerate evidence together when the pilot scenario or the window changes. The UIA log names the screenshot files rather than this machine's absolute paths, replaces the worktree, configuration, output and temporary directories with placeholders (`<worktree>`, `<config>`, `<out>`) and names the diagnostics archive by its file name, and it includes the app's session log lines (`<config>/logs/openscl4.log`) that prove one session opened at a time and the last one closed before exit. They are acceptance evidence for the open pilot tickets, not release marketing screenshots. Device implementation work is described in [the protocol development guide](device-development.md). Feature/bug reports belong in [OpenSCL4 Issues](https://github.com/SckraT/OpenSCL4/issues); translation updates arrive as pull requests here. Upstream's translation host is not automatically connected to this fork.

## Historical material

[Origin and historical assets](history/upstream.md) distinguish inherited screenshots, store metadata, dependencies and release records from current OpenSCL4 deliverables. Preserve copyright and license notices when editing inherited code. Keep release keys and local data out of Git.

The Liberty 4 NC pilot reports both earbud and case batteries, both firmware
versions, the extended sound mode and gaming mode from the reference state in
[core/data](../core/data/README.md#a3947-and-a3955-state-reference). Add
--cycle-mode to switch gaming mode and restore its original value. The P40i
pilot reports both earbud and case batteries, both firmware versions and the
extended sound mode from its own reference state. Add --cycle-mode to switch
the ambient mode and restore it. No identity response is recorded for either
model, so both are discovered from the state response. Each result requires a
fresh state response.
`sh
cargo run --locked -p openscq30-cli -- pilot --mock-model A3947
cargo run --locked -p openscq30-cli -- pilot --mock-model A3955
`
