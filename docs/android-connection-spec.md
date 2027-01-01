# Android connection policy

Follow the [Android route](architecture/overview.md#android) for startup and the [interface contract](android-interface.md) for what the user sees. [ADR-0004](adr/0004-autoconnect-companion-presence.md) covers companion presence. The [original connection design](history/archive.md#plans) records older proposals and their implementation sequence.

## Phone link and control

Track Bluetooth access, the phone link for each address and app control separately. A phone can stream audio without an app session. A confirmed loss of the audio link can invalidate a previously ready session even while the control socket remains open.

### Phone link source

The monitor combines these observations per device while the list or service needs them.

1. Seed the link set on start and refresh it on resume. Read A2DP and HEADSET through
   `BluetoothAdapter.getProfileProxy`. On Android 16, `BluetoothManager.getConnectedDevices`
   throws `IllegalArgumentException: Profile not supported` for these profiles.
   Use it only for GATT/GATT_SERVER and skip unsupported profiles.
2. Observe live `ACTION_ACL_CONNECTED` and `ACTION_ACL_DISCONNECTED` broadcasts.
3. Listen for separate `ACTION_CONNECTION_STATE_CHANGED` broadcasts for `BluetoothA2dp` and
   `BluetoothHeadset` (HFP). Track both profiles independently for each address.

### Confirmed audio disconnect

Android Settings can disconnect both audio profiles while the vendor socket stays open and
no ACL disconnect arrives. Apply the same rule regardless of which side initiated the change.

- Keep control when one audio profile disconnects and another remains connected for that device.
  A media pause, route change or intermediate `STATE_DISCONNECTING` alone does not close control.
- When the last active audio profile reaches `STATE_DISCONNECTED`, record the loss for that
  address. With Bluetooth access ready, report `NotLinked` and stop control immediately, even
  if ACL, GATT or a previous `Ready` still suggests a connection.
- Clear this pause on a connected audio event for the same device or on a fresh positive
  observation from a new audio profile subscription. At startup, the other profile's first
  report may arrive late and confirm it remained connected. Discard a proxy report for a
  profile that already signalled its own disconnect during that subscription.
  ACL alone, another device, stale callbacks and repeated `Ready` publications cannot clear it.
  Follow the recovery policy below before resuming writes.
- Remember a loss counter per address. If Android reconnects before a `StateFlow` collector
  observes the gap, the counter still invalidates the previous session. A collector that
  already sees the replacement session must not request a second reopen.
- A cold start, failed profile query, lost proxy or empty scan alone cannot establish this loss.
  When evidence is incomplete, a controlled device may remain `Unknown` without blocking
  writes. Refresh on start and resume. Keep addresses in memory and out of diagnostics.
- Bluetooth off, missing permission and an unsupported adapter independently block control.
  Show the access reason even if link observation is unavailable. An explicit ACL disconnect
  also blocks control independently of a missing profile event.

- A confirmed disconnect takes precedence over stale `Controlling` status. Reserve
  `Unknown` with active control for incomplete evidence without a confirmed disconnect.
- MAC comparison is case-insensitive.
- Demo devices have no real link/control axis and keep the "Демо" state.

## Recovery

### Modular Android policy (#510)

[AutoConnectCoordinator](../android/app/src/main/java/io/github/sckrat/openscl4/features/autoconnect/AutoConnectCoordinator.kt) owns recovery. The Rust session uses `ReconnectPolicy::External` so there is only one retry loop per target.

1. On confirmed loss of the last audio profile, make the current screen read-only immediately.
   Retain the last confirmed settings with a connection reason. Report control unavailable to
   the service, notification and widgets. Reject new submissions before dispatch. A pending
   write interrupted by the loss ends as `Disconnected` or `Unconfirmed` without success feedback.
   Recheck the session at the Android bridge and again after dispatcher waits immediately
   before socket connect and write. This includes live EQ values already queued in Rust.
   A queued operation must not escape through a still-open socket.
2. Suspend automatic opens and retries for this address. If the saved target is already known
   to be a real device, include pending Bluetooth service discovery in the pause. Allow up
   to 1.5 seconds before starting to release an established RFCOMM connection. This delay
   never extends write access. Waiting for audio consumes no recovery budget. Hide Retry
   on the screen, notification and widget until an attempt can run.
3. On audio return, replace the old session even if the profile returned during the delay.
   Start one recovery for the still-selected target. Require a new session token and a fresh
   `Ready` snapshot before enabling writes. Never replay pending commands. A short LDAC/AAC
   interruption follows the same rule without a terminal error during the pause.
4. An explicit disconnect, device switch or service shutdown cancels pending recovery for
   the old target. Late callbacks cannot take control away from the newly selected device.

## Verification

Run the [coordinator tests](../android/app/src/test/java/io/github/sckrat/openscl4/features/autoconnect/) with `./gradlew :app:testX86_64DebugUnitTest --tests '*AutoConnectCoordinator*Test'` in `android/`. See the [build guide](build-android.md) for setup.

Exercise partial and final audio disconnects, loss without an ACL broadcast,
an initially empty scan, unrelated devices, duplicate events, late session callbacks,
return during the release delay and return after more than 30 seconds. Interrupt UUID lookup,
socket preparation and a write queued on the service dispatcher. Verify that no new write
reaches the bridge during the pause and only one new session synchronizes on return.

On Pixel 8 Pro with A3954 firmware 04.29, use **Disconnect** in Android Bluetooth settings
while leaving the radio enabled. Verify the read-only snapshot, unavailable controls,
no success notification and no automatic RFCOMM reopen. Reconnect in Settings and check
fresh values before a reversible write. Repeat separately with the entire adapter off/on
and with a codec switch. Record the observed profile transitions without device identifiers.
