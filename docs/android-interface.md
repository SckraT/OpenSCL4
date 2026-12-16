# Android interface

The Android interface uses three main destinations: Device, Presets and Settings.
Device pages are built from the settings exposed by the active device. Liberty 4
Pro has a dedicated illustration; unsupported features are omitted for other
models. **All device settings** retains access to every native category, including
capabilities that do not have a dedicated page.

## Navigation and connection

Back from a device subpage returns to its parent. Back from the device overview
opens the paired-device list and keeps the foreground connection active. Closing
the activity also leaves the service running. The device menu and notification
provide an explicit Disconnect action. Selecting the connected device again
reuses its connection; selecting another device cancels the previous connection
before opening the next one. Removing the active saved device also closes its
control connection; removing another saved device leaves the active connection alone.

Connection failures retain a Retry action. When Bluetooth is disabled, the
failure screen offers Android Bluetooth settings. Demo devices remain available
for interface testing without headphones.

## Device values

The native library supplies option labels, ranges, precision and current values.
Capability enumeration and setting reads run on a background dispatcher, so a
slow native query does not block the collecting UI thread during recreation.
The overview displays a loading indicator until its first setting snapshot arrives.
Battery fractions preserve the model's resolution, including coarse case charge
levels. Equalizer edits send one complete vector when a drag finishes; numeric
entry validates the device range and decimal precision before applying it.
Other numeric sliders also commit when the gesture finishes, so leaving a page
cannot cancel a delayed write. Multi-select labels toggle their complete row.
Preset matching is determined from the enabled fields and current device values.
The separate last-successfully-applied mark is recorded only after native
activation succeeds and is cleared on disconnect; it does not prove the current
values still match. Changing equalizer values retains the native spatial-audio side effects.
Settings shared by several native categories appear once in the editor. New
presets capture each setting once; toggling a field in older presets updates all
stored occurrences of that setting.

Multipoint disconnection and forgetting a saved device remain distinct actions.
Case features represent the controls actually exposed by the device protocol.

## Appearance and accessibility

The default palette uses violet accents, warm backgrounds and sage device cards.
System wallpaper colors remain an optional preference, and existing explicit
preferences are preserved. Light, dark and system appearance are supported.
Onest is bundled under the SIL Open Font License, included in application assets.
Interactive controls use Material semantics and at least 48 dp touch targets.
Large text removes the decorative overview illustration and stacks battery cards;
device pages and notification-slot settings can scroll.

## Validation

Unit tests cover connection ownership, binding and retry behavior, equalizer
precision, preset matching, range quantization, battery fractions and UI
responsiveness while synchronous native reads are blocked.
`SoundNavigationTest` exercises real demo-device writes and connection-preserving
Back navigation. Existing device-setting, migration and notification tests use
the new interface paths.
The modular pilot's JVM tests cover the virtual A3954 session through the UniFFI
bridge: the confirmed battery and mode snapshot, the typed change and restore
results, keeping the session when the screen is left, re-subscribing to the
service on re-entry, releasing the subscription when the service is closed, and
releasing it from inside the listener callback. The same shared state flow feeds
the pilot's Compose screen, notification, settings widget and LDAC tile. The
projection carries the confirmed model, firmware, battery, sound mode,
equalizer curve and LDAC flag together with the write admission the Rust adapter
derives from the shared core; the screen renders the mode options, curve and
LDAC value only from that projection, and each action shows the session's typed
result instead of the requested value. Leaving and re-entering the screen shows
the revision the service published meanwhile, a revision of a replaced session
never reaches a surface, and no surface representation carries a MAC address or
serial number: the card shows the model and firmware, the widget uses the
public model code (or its localized fallback name) and the notification shows
the same model. The notification and the widget offer explicit Disconnect and
Retry actions that go through the modular action receiver to the same coordinator
that owns opening and reconnecting; the resulting typed state is published
through the shared flow and updates every surface. The notification reuses the
device service channel and notification id and is not ongoing; while the legacy
device service runs it owns the device notification, widget state and tile value,
and the modular surfaces stay suppressed until it stops. Revisions are ordered by
the coordinator's monotonic surface sequence rather than by the per-connection
generation, so a replaced session that restarts its generation from one is still
the newest revision and a delayed revision or write result is dropped. The
settings projection only translates the shared core's public capabilities,
confirmed-state predicates and typed errors; the pilot offers no writable
transparency position because the core names none. The quick-preset action
captures the confirmed fields and applies them through `ApplyQuickPreset`; named
quick presets with stored slots remain the existing storage path and the 1.x
migration (#274). The notification is built by the pilot itself because the legacy builder belongs to the legacy foreground service and its connection model, and the modular pilot has no foreground service before #276/#278; it reuses the same channel and id. At process start the presenter publishes the inactive surface, so a Ready widget state cached by the previous process cannot survive without a live session. A notification or widget action carries the surface revision and the process identity it was built for; an action of a replaced session or of a previous process is ignored, and a slow action ends at the broadcast budget. Reopening the pilot screen after a typed loss does not start another attempt; Retry remains the explicit action. The settings projection keeps the model's measured band count in the quick preset while the session's shared equalizer setting is padded to ten bands by the core rule. Each action carries the session token and surface revision of the snapshot it was built from: a write decided from snapshot A is refused when session B replaced it, a disconnect or retry of a replaced revision is ignored even when it was already queued, and a displayed snapshot without a session is a typed refusal. The legacy service retains the shared surfaces until its final widget write completes, including when a replacement service starts during cleanup. A failed or skipped publication keeps the latest pending revision and retries it; the selection of the pending pair, its owner and the delivery share one lock, so a late retry cannot publish over a newer revision. Cancelling a recovery attempt releases the socket the attempt opened, and an explicit Disconnect is preserved when the screen is re-entered, with Connect remaining the explicit way out. A process start clears only a stale modular widget state so the legacy widget keeps its paired-device list. The LDAC tile submits the typed setting write through the
service while a modular session is open and keeps the legacy path otherwise.

### Closed mode: one service state for Compose, notification, widget and tile (#430)

In the closed mode the standard screen, the device notification, the settings widget and the LDAC
tile all read the one `AutoConnectCoordinator.pilotState` that the service's single UniFFI
subscription publishes. `ModularPilotSurfacePresenter` maps each monotonic surface revision once and
hands it to `AndroidModularPilotSurfaceSink`: the notification is built by `ModularDeviceNotification`
from the confirmed snapshot (mode, LDAC and the configured featured settings of
`ModularSnapshot.catalog`, plus quick-preset buttons from the stored slots of the model); the widget
state gains the session revision and, per placed widget, the configured rows `modularWidgetRows`
from the same catalog; the LDAC tile state carries the session revision. A notification or widget
action carries the surface sequence, session generation and session revision
(`ModularPilotActionRequest`): a disconnect, retry, quick preset or setting write is ignored when its
sequence or revision is no longer the displayed one, and `writeSetting`/`applyStoredQuickPreset`
re-check the token and revision before any frame; the Rust stored-preset command takes the session
token and expected revision and refuses `StaleSession`/`StaleRevision` before it reads the store or
dispatches a write. Quick presets are offered only on a fresh writable Ready revision, only for
existing stored presets and never when the preset library cannot be read; a recovering or read-only
snapshot keeps the last confirmed values without write controls, and a recovering widget shows its
configured rows from the last confirmed catalog as read-only. `INFORMATION` rows are always values
without controls (`WidgetSetting.Information`); unavailable or read-only actions are blocked.

In the closed mode the `DeviceService` foreground notification is built from the same projection and
the legacy `NotificationBuilder`/`sendNotification` path is suppressed, so the two publishers no
longer race for the same notification id; starting the service reconstructs the notification and
re-delivers the current revision via `ModularPilotSurfacePresenter.refresh()` without a new
subscription. The widget configuration screen reads the same `ModularSnapshot.catalog` while the
modular surfaces own the session (and keeps the legacy device when the legacy service owns them);
the stored `settingIdsKey(model)` and notification slots are unchanged. An explicit Disconnect from
the notification or widget closes the session through the coordinator (`DisconnectOutcome`:
`DISCONNECTED`, `STALE_REVISION` or `STALE_SESSION`) and stops the closed-mode service only after
this exact revision/session was released; a stale Disconnect leaves the newer session and service
untouched. The screen releases its binding only when `DeviceService` reports that it is no longer
running: a `Closed` revision from the live service's switch back to legacy (with
`modularSession=false`) keeps the surface bound and follows the legacy connection, while
`DeviceService` publishes `isRunning=false` on `ACTION_DISCONNECT` before `stopSelf()` so an
explicit surface Disconnect still releases the binding and lets the bound-only service finish
`onDestroy`. The channel label is the shared `modular_pilot_notification_channel` resource.

On the emulator (`Pixel_8_Pro`, x86_64, API 37) `ModularSystemSurfacesInstrumentedTest` covers the
closed-mode foreground notification, its `PendingIntent` actions and refusal of a stale
sequence/viewRevision/session token, the Glance widget state/configuration source and
revision-bound writes, the LDAC tile state and write, and the background/recreation lifecycle; the
the strengthened tests passed on head `4f84e070e` (48/48 after the first review fixes); the later closed→legacy unbind fix is covered by JVM tests and awaits an emulator slot.
Host-JVM Robolectric checks cover the closed-mode notification builder/channel, the
POST_NOTIFICATIONS gate of BOOT_COMPLETED/MY_PACKAGE_REPLACED starts and the BLUETOOTH_CONNECT
refusal without simulator fallback. Real RFCOMM loss, real process/system restarts, live permission
revocation and manual SystemUI clicks remain for #276/#431.

The 1.x profile import runs at application start through the shared
`merge_legacy_profiles` function: the source database is read-only, its snapshot
is retained, the versioned store is published atomically, and the 1.x profiles and
quick presets whose model and name the store does not have yet are merged into it,
while every record an earlier 2.0 build already saved wins a conflict; a repeated
start adds nothing and leaves the store untouched. A completed import is marked
with a versioned `profiles-migration.json` next to the store, so an existing
`profiles.json` that a pilot build saved first is not mistaken for a finished
migration, and so a marker of the first format that never recorded a merge is
re-run and rewritten instead of being trusted. A marker write that fails after the
store was published keeps the import failed with its typed cause and its Retry,
and the migrated preset library reports the incomplete import instead of listing
the store, so an unfinished import is never presented as active; a retained
snapshot alone is retried without the source. A start that finds only the published
store, with neither the 1.x database nor its retained snapshot, is the completed
state already on disk: it is marked and read normally instead of being reported as
an incomplete import. A Room quick preset slot keeps
resolving by the model and preset name it stored: the slot's 1.x spelling goes
through the shared stored-model-code rule, which is the public code of a known
model and the verbatim name of an unknown one, and the same rule wrote the store's
keys, so a slot saved by 1.x resolves before and after the import. The bridge
applies the stored sound mode, its level and the equalizer through the shared
saved-preset conversions the Desktop pilot uses, and the pilot reports how many
stored 1.x fields stay outside its projection; a model that writes only the mode
reports a stored level as such an omitted field instead of applying it. The
retained 1.x database keeps the saved devices and the manual equalizer-profile
import, and the widget, tile and preference files are untouched.

A quick preset retains the confirmed position of a supported sound mode, including
an ANC position below the maximum. Each new legacy ownership cycle also advances
the ownership generation so a brief takeover still triggers modular republication.
Adding or reconfiguring a widget seeds it from the current pilot revision while
the pilot owns the surfaces. Manual configuration returns success after Glance
accepts the first update. Pinning from the app uses the launcher's widget ID to
schedule the same initialization through WorkManager. A retry rereads the
current state, including the legacy state when the pilot has since closed. The
collector and retry loop read the current revision after taking the publication
lock so they cannot roll back a freshly configured widget. The widget keeps a refresh
pending until Glance accepts it, including when a retry finds the state already
saved.

Deterministic lifecycle tests
deliver the listener events in a controlled order: a revision of a replaced
registration and a delayed initial snapshot of one registration are ignored, a
reopen waits for the previous link and registration, and a screen that leaves
during an accepted cycle lets the cycle finish. An explicit close ends the
queue before it waits for the accepted cycle, so the cycle reports typed results
and writes no restore frame after the click. The Rust bridge tests cover the
ordered initial snapshot, the confirmed settings projection and its availability,
the quick-preset, sound-mode and LDAC writes with their typed results, a typed
refusal before any frame, concurrent mode cycles restoring the confirmed
original mode, an explicit close during a held mode write, a subscription
released from the listener callback, and the external reconnect policy that
reports a lost link as a typed failure without another attempt.
The coordinator tests use virtual time and a manual dispatcher. Duplicate opens
share one attempt, a typed loss recovers while autoconnect is off, and the
30-second window ends with the typed cause and Retry. The queue reads the active
registration's latest snapshot before publishing `Ready`. After a timeout, Retry
waits for the expired open to finish and releases any socket it opened. Explicit
disconnect clears the connection, and queued revisions cannot restart it. An
attempt can continue after the bridge releases a socket and reports its typed
failure.

An allowed ACL or profile event, including a companion-presence reconcile,
continues to start the legacy device service. The modular pilot only accepts
events for the single saved, non-demo A3954 associated with its manual launch.
The virtual session opens on manual request while the saved-profile lookup
runs separately. The coordinator rechecks the autoconnect toggle when it
consumes an OS request. Explicit disconnect clears the binding and cancels the
lookup. A delayed result cannot restore a previous binding. The modular
transport's only virtual entry point is the explicit `ModularSessionService.openDemo()`.
The real entry point `ModularSessionService.openReal(target, connector)` takes the
selected paired device address and the RFCOMM service UUID that the caller (#422)
chooses from `BluetoothDevice.uuids`. Kotlin's `AndroidRfcommConnector` connects the
`BluetoothSocket` with that UUID, reports metadata for the connected socket (the
remote address observed from the socket's `remoteDevice`, and the selected UUID —
Android does not expose the opened UUID independently) and pushes read chunks into
the bounded Rust queue of `AndroidRfcommLink` from an I/O thread. The provider
compares that metadata with the requested target (catching a connector that opened
another target; the UUID comparison is not an independent observation), hands the
socket to `LinkTx`/`LinkRx` and maps platform failures onto the typed transport
results; a failed real target never falls back to the virtual A3954 or the legacy
path. Selecting that target from the standard `DeviceService` is
[#422](https://github.com/SckraT/OpenSCL4/issues/422); the release default stays
unchanged until [#278](https://github.com/SckraT/OpenSCL4/issues/278), and hardware
acceptance remains [#276](https://github.com/SckraT/OpenSCL4/issues/276).

The real RFCOMM bridge tests drive the exported service with a scripted connector
and with the virtual A3954 behind a connector that feeds chunks like the Android
read loop: fragmented chunks and several frames in one read, parallel read and
write, typed EOF and write failures, permission denial and revocation, open
cancellation, target switches, a pending receive released by close, late chunks,
repeated close, a bounded queue with backpressure and the write refused until the
fresh state sync. Kotlin JVM tests cover the socket connector with mocked Bluetooth
devices and a blocking fake socket, including the real generated bindings, typed
failures and the absence of a demo fallback.

The standard `DeviceService` reaches the same session in the explicit closed mode
("Modular session (closed pilot)" in Settings, off by default until #278). It chooses
its backend before opening a socket: without closed mode the legacy path is unchanged,
and in closed mode the saved record decides between the real RFCOMM target and the
explicit virtual A3954 demo. The real target is resolved from the saved address and
the RFCOMM service UUID of `BluetoothDevice.uuids` — the Soundcore vendor service when
present, otherwise the serial-port profile — so D1202 and D1202C are selected by the
reported UUID, never by the saved model or the device name. A demonstration record of
another model is refused instead of opening the A3954 simulator or the legacy path,
and a missing or unreadable saved record, a denied permission or an unavailable
device is a typed cause before any socket opens. Only a saved record is a
closed-mode target: a presence event for an associated address without a saved
record ends in the typed `DEVICE_NOT_FOUND` and opens nothing. The target is
resolved once per selection and kept for every recovery attempt of that campaign,
so a record that changes meanwhile cannot turn a demo selection into a real target. Manual
selections from the device list, presence events and the session's
typed RFCOMM loss all enter the one `AutoConnectCoordinator` queue: coinciding
requests share one attempt, selecting another device releases the previous
subscription, queue and socket before the next target opens, and a late revision or
outcome of the replaced session is ignored. Before a closed-mode selection opens
anything it cancels a legacy connection attempt and waits for its native cleanup
(including a `Connecting` attempt that has no manager yet); a selection superseded
during that wait opens no socket, and switching back to legacy waits for the
modular release first. The same handover is used by a presence/SystemOpen request: the coordinator hands
it through the process-wide legacy-connection gate to the running service, which
releases the legacy connection in the same selection generation and transition
slot as a manual selection. Disconnect, a stop or another selection during that
wait invalidates the pending presence request before it can take ownership or open
anything; after the wait the closed mode and autoconnect switches are re-read, so
turning either off prevents the open, and a failed legacy release is reported
without opening the modular session. The shared surfaces move to the modular
presenter only after the release succeeded. Without a running service there is no
legacy connection and the coordinator opens the target itself. A presence event
and the DeviceService start it triggers for the same device are one pending
request: the start carries a system-event origin through the service intent and
coalesces with the pending presence (or upgrades a pending start of the same
device), so the autoconnect and idle-state checks still apply after the release.
A manual selection of that pending device marks the request as manual: the
autoconnect switch gates OS events only, so a manual request still opens while
autoconnect is off. The origin is claimed atomically before ownership, and the
shared surfaces and ownership flag move to the modular presenter only after the
coordinator's admission checks pass. A failed legacy release also aborts a switch
back to legacy before another legacy connection starts. With
`ReconnectPolicy::External` the
loss of an active session starts the 30-second recovery without another ACL event
even when autoconnect is off; writes stay unavailable until a fresh synchronization,
an explicit disconnect cancels pending attempts, and the last confirmed snapshot with
the typed cause and Retry remains shown. `DeviceService` exposes the shared
`ModularPilotState` flow for the standard screen (#424), keeps the session when the
screen is left, and releases the subscription, the command queue and the socket when
the service stops. No address, serial number or source name reaches a log, error or
screen: the autoconnect, receiver, battery and legacy RFCOMM log lines use the
redacted address placeholder, and the legacy Connecting notification shows the
generic connecting state instead of the address.

The connection handover tests run over the real `DeviceConnectionController`, the
coordinator, `ModularDeviceService` and the counting fake bridge: the legacy→modular
wait, superseded selections, release of the subscription, queue and socket on
disconnect/stop, and the absence of a legacy fallback. Discovery tests cover the
permission, adapter, bonded-device and UUID causes of the Android target source.

## Closed-mode standard screen

In the closed mode a normal saved-device selection opens the existing device card and pages in
`DeviceSettingsScreen`'s destination, backed by `DeviceService.modularPilotState` through
`DeviceServiceConnection`. The legacy `connectionStatusFlow` is not used to present that session: in
the closed mode it can remain `AwaitingConnection` while the modular service is connected. The
service's in-process target address (`DeviceService.modularTargetAddress`) identifies which saved
record owns the session. Each coordinator publication also carries an opaque `targetKey`, published
atomically with the view, session token and sequence and advanced when the coordinator begins a
campaign or refuses a selection. `OpenSCQ30RootViewModel` only publishes a shared state whose target
matches the selection and whose `targetKey` and sequence are newer than the values captured when
that selection started. Sequence alone is not enough: the service handover sets the new saved
address before the coordinator processes the selection, while the old device's live session can
still publish a new sequence; that revision keeps the old key and is rejected, so a previous
device's snapshot cannot appear on the new device's card. When the Activity is recreated or the
screen is re-entered, the matching service session is adopted; the screen never calls `openSession`
itself. One service listener registration survives Activity recreation, configuration rotation and a
background update while the Activity is stopped; returning to a normal device selection, after a
recreation, also closes the active modular session if its saved record is forgotten.

`ModularDeviceSettingsScreen` keeps the existing overview, card, section pages and setting editors.
The catalog of the displayed confirmed revision is the only source of rows, types, ranges, options
and availability: the overview's battery tiles come from the shared battery rows, the card shows the
snapshot's firmware beside the translated public model code, and a row absent from the catalog is
absent from the screen. Shared presentation controls still hide or disable dependent controls such
as spatial-audio details. A3062 sub-modes and the A3949 read-only custom equalizer come from their
own catalogs; the A3949 screen has no sound-mode, LDAC or other model's rows. Local equalizer-profile
import/export actions are hidden until #426 connects the local command path. Quick presets and
notification-slot configuration are not offered by this screen yet (#426); the notification renders
the stored slots from the shared snapshot (#430), and the equalizer group uses the generic catalog
editors until #425. The default backend remains legacy until #278.

A setting action is sent only through the service's `writeSetting`, with the session token and
revision of the displayed snapshot. While the request is outstanding, the row shows a disabled
pending marker and the screen shows the existing progress banner; the pending value is not recorded
as confirmed. A batch keeps every step's pending markers and rejects another submission until its
last step has finished, including while it waits for the fresh confirmed revision between two steps,
so the screen cannot re-enable the controls and race that revision with a concurrent write. The
feedback banner renders the session's typed result: `Applied` (confirmed by fresh
state), `AlreadyInState`, `Accepted` (acknowledged but not confirmed by state), `Rejected(reason)`
before a frame, `Failed(Unconfirmed | ConfirmationInterrupted | Disconnected | ...)`, and the
sleep-audio partial/mismatch outcomes. The confirmed rows come from the next published revision, not
from the requested value or the write result's snapshot. The positioned mode scale's second write
waits for the fresh confirmed revision. During reconnecting or a lost window the last confirmed
snapshot stays visible, controls are read-only, the typed cause is shown, and after the recovery
window Retry calls the same coordinator. Controls become writable only again on a fresh `Ready`
revision. A new selection, Activity recreation or a replaced session token clears pending markers
and feedback, and a late result of the old session is dropped. No address, serial number or source
name crosses into the screen; the in-process target address is used only to attribute navigation
and state.

The closed-mode screen uses the existing Material theme, layouts and localization resources. The new
firmware line, pending banner, typed result and read-only/reconnecting/lost banners use the existing
theme colours and wrap at large font scales; the mode tiles stay selectable radio buttons with the
selected state and at least 48 dp targets, unavailable rows keep their shared reason text, and the
write feedback and pending banners are polite live regions. Russian translations cover the new
strings and the modular statuses, failure reasons, write results and rejection reasons used here.
Existing overview, card and settings texts remain the existing localized resources.

The standard-screen JVM tests cover catalog grouping and availability mapping, the write token,
revision, pending marker, typed results, old-session result dropping and fresh-revision batches;
`OpenSCQ30RootViewModelTest` covers target attribution, stale-snapshot filtering, a single open and
the coordinator retry, and forgetting the active target that a recreated screen adopted without a
local selection. `ModularDeviceSettingsContentTest` checks that local profile actions are absent from
both the grouped and flat settings lists; the Rust `catalog_tests` cover the exact A3062 mode options,
ranges and values and the full A3949 row list. The emulator Compose tests cover the existing overview and editor
with A3954/A3062/A3949 snapshots, A3062 sub-mode visibility, the read-only A3949 curve, recovery,
lost and permission-denied states, Retry, light/dark themes, 2x font scale, Russian resources and
the telephone semantics. The A3062/A3949 Compose fixtures are hand-built snapshots shaped after the
rows and mode options confirmed by the virtual Rust `open_with` tests, not a production open for
those models; they cover UI behavior only, and exhaustive row, value and availability claims stay
at the Rust boundary. `ModularDeviceScreenLifecycleTest` runs the real Android service with the
virtual A3954, switches NoiseCanceling → Normal → NoiseCanceling, rotates the Activity both ways,
recreates it, stops and resumes it, publishes a confirmed mode change while the Activity is stopped,
and returns to the list while asserting one session token, one service listener registration
(`subscriptionCount`) and advancing confirmed revisions.

Build one architecture with `assembleArm64-v8aDebug` for an arm64 phone or
`assembleX86_64Debug` for an x86_64 emulator. Run Android instrumentation with
`connectedX86_64DebugAndroidTest`, or `connectedArm64-v8aDebugAndroidTest` on an
arm64 phone. Emulator demo checks do not establish physical Bluetooth behavior or
Pixel gesture-animation behavior; those require a phone and headphones.

A connected test task fails when a device ran no tests or no results were
written, including a test filter that matches nothing. AGP reports an
instrumentation that crashes before its first test as a passing run with zero
tests, so the build checks the result files itself; read the crash with
`adb logcat -b crash -d` on that device.

Software emulators can pass `-e uiTimeoutMillis 60000` to the instrumentation
runner to extend asynchronous waits. The default timeouts and state assertions
remain unchanged on regular devices.

## Settings catalog

The modular snapshot publishes the state-backed rows of the shared settings catalog on its
confirmed revision. Each entry keeps the legacy camelCase `SettingId` and category, the shared
`Setting` value (type, confirmed value, range or options and localized labels), its
`ModularSettingKind` and the availability reason the shared `availability` rule derives from the
same state map: controls, read-only information and actions are not mixed into one value shape.
A missing row stays absent, an optional select can still carry no selection, and `false` and `0`
keep the types of a toggle and a range. The UniFFI boundary therefore carries the shared catalog
and its rules instead of a Kotlin copy. A read-only equalizer (`Setting.Equalizer { read_only:
true }`, the A3949 custom curve) reports `ReadOnly { reason: ModelWithoutWrite }` from the shared
rule and accepts no typed value; the same reason is used by the legacy client and its text.

`ModularSessionService.writeSetting(sessionToken, revision, settingId, valueJson)` requires the
service session token and snapshot revision the action was decided from. A stale token, a stale
revision, an unknown or read-only setting, an unavailable setting, a malformed value or one
outside the reported type, range, options or gain bounds is a typed `ModularWriteResult` refusal
before any frame. `StaleSession` is the refusal while a newer session is open in the service;
after an explicit close the session is gone and the call is `ModularServiceError::NotOpen`.
`Closed` is the refusal of a still-attached session in a terminal state, `NotReady` is returned
before the first confirmed state and an unknown identity is `ReadOnly`. An action accepts both of
its legacy boolean spellings — the CLI trigger `true` and the `false` read placeholder from the
Kotlin `Setting.Action.toValue()` wrapper. A translation through `lib/src/client/catalog.rs` dispatches the typed
`SessionCommand`; `Applied` is confirmed by fresh state, `Accepted` by a device acknowledgement,
`AlreadyInState` by the session's fresh pre-read, and `Unconfirmed`, `ConfirmationInterrupted` and
`Disconnected` stay distinct from either confirmation. A write of the D1301 `autoSwitchOnceAsleep`
choice runs the shared `lib/src/client/catalog.rs::write_sleep_audio` orchestration, also used by
the CLI executor: it writes the enable flag, then the post-sleep action when the fresh state
differs, refreshes the confirmed state after each step and checks both fields before reporting
`Applied` or `AlreadyInState`. The shared outcome keeps `SleepAudioPartial` (the flag changed,
the action failed afterwards, with the last confirmed sleep-audio state) and `SleepAudioMismatch`
(the fresh state carries another choice) as their own `ModularWriteResult` variants, so a client
never reports a partly confirmed choice as applied. The session also refreshes its remembered
sound-mode strengths from every published confirmed snapshot and from the state each catalog
write builds on, so an externally changed strength is restored instead of a stale one. An unknown
model remains a read-only connection with no catalog and no write. The Kotlin
`ModularDeviceService.writeSetting` wrapper takes the typed `Value` and the displayed token and
revision; `ModularPilotSnapshot.catalog` maps the same rows into the pilot vocabulary. Local
profile operations (#426) and the targeted D1301 timer/alarm reads (#429) connect their own
read-out and commands in those tasks; with the empty read-out those rows are absent from the
catalog. The Rust bridge tests are
`android/src/modular/catalog_tests.rs` and the real-binding JVM tests `ModularCatalogTest.kt`.

The child tasks connect the remaining families without a second command path: #425 uses the
state-backed equalizer and factory-profile rows already published (`volumeAdjustments`,
`presetEqualizerProfile`); #427 the button rows; #428 the state-backed extended modes and LDAC.
#426 adds the profile read-out (`Readout.profiles`) and the `Command::Local` profile operations;
#429 adds the service-owned targeted `Readout` (auto-stop timer and alarm list) and the typed
`AutoStopTimer`/`Alarms` outcomes, while the sleep-audio choice is already a two-command catalog
write. #430 consumes the same `ModularSnapshot.catalog` through the service flow. None of these
paths adds raw frames or device identifiers to the UI.

The stock path's capability inventory is recorded separately in the
[Android model parity matrix](model-parity-android.md): 40 registry codes, the
read/write/notification/widget rows and the system actions and storages, with
`docs/model-parity-android.json` as the machine-readable manifest and
`scripts/model_parity_android.py --check` (A0) / `--check --strict` (A6, #431)
as the gate. At ROOT_SHA the stock screens used the legacy `OpenScq30Session`; with #424 the
closed-mode standard screen consumes the shared catalog and session, while the default path still
uses the legacy backend. The matrix rows remain tracked gaps: the per-family evidence (#425–#429),
the shared notification/widget/tile surfaces (#430) and the 40-model #431 gate are still pending.
Updates to a row keep its real status and `--check --strict` stays red until #431 closes those gaps.
