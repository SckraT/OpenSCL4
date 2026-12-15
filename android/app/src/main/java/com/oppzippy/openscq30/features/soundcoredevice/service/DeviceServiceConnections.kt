package com.oppzippy.openscq30.features.soundcoredevice.service

import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/**
 * Chooses the backend of each connection selection and serializes the handover between the legacy path
 * and the modular session of the closed mode.
 *
 * A closed-mode selection first cancels the legacy connection and waits until its native attempt released
 * everything: a `Connecting` attempt has no manager yet, so `DeviceConnectionController.close()` alone
 * would let the old RFCOMM connect race the modular socket. A presence/SystemOpen request is handed to
 * the same handover through [LegacyConnectionGate] and [submitPresenceOpen]. Every request gets a
 * selection generation and a transition slot; disconnect, a stop or another selection bumps the
 * generation, so a pending presence or manual request is invalidated while the legacy connection is
 * still being released and can neither take ownership nor ask the coordinator to open. The shared
 * surfaces move to the modular presenter only after the legacy release finished.
 *
 * [disconnect] supersedes every pending selection and returns only after both backends released what
 * they held; `DeviceService` calls it for ACTION_DISCONNECT and [stop] on destroy.
 */
internal class DeviceServiceConnections(
    private val legacy: DeviceConnectionController,
    private val modular: AutoConnectCoordinator,
    private val isClosedMode: () -> Boolean,
    private val scope: CoroutineScope,
    private val onLegacySurfacesReleased: suspend () -> Unit = {},
    private val onLegacySurfacesAcquired: () -> Unit = {},
    private val onLegacyReleaseFailure: (Exception) -> Unit = {},
) {
    private val lock = Any()
    private val transitions = Mutex()

    /** Bumped by every selection, presence request, disconnect and stop; awaited work compares it. */
    private var selection = 0L

    /** Set by [stop]: a destroyed service never starts another connection. */
    private var stopped = false

    /** True once this service selected the closed mode; the legacy surfaces and disconnect cleanup follow it. */
    @Volatile
    var modularUsed: Boolean = false
        private set

    /**
     * True while this service's connection is routed to the modular session: from the handover until a
     * switch back to legacy or a disconnect. This is the owner flag of the connected state, independent
     * of the closed-mode preference (which may change while the session stays active).
     */
    @Volatile
    var modularActive: Boolean = false
        private set

    /** True while this service's modular session may still be open or opening. */
    private var modularSessionOpen = false

    fun select(macAddress: String) {
        val request = synchronized(lock) {
            if (stopped) return
            ++selection
        }
        if (!isClosedMode()) {
            if (!modularUsed) {
                // The default legacy path connects synchronously, exactly as before the closed mode.
                onLegacySurfacesAcquired()
                legacy.connect(macAddress)
                return
            }
            scope.launch { switchToLegacy(macAddress, request) }
            return
        }
        modularUsed = true
        scope.launch { switchToModular(macAddress, request, fromSystemEvent = false) }
    }

    /**
     * A presence/SystemOpen request for a saved device, handed over by [LegacyConnectionGate].
     *
     * It runs in the same selection generation and transition mutex as a manual selection, so a
     * disconnect, a stop or another selection while the legacy connection is released invalidates the
     * request before it can take ownership or ask the coordinator to open anything. Returns true when
     * this service took the request (a service that is stopping drops it as handled).
     */
    fun submitPresenceOpen(macAddress: String): Boolean {
        val request = synchronized(lock) {
            if (stopped) return true
            ++selection
        }
        modularUsed = true
        scope.launch { switchToModular(macAddress, request, fromSystemEvent = true) }
        return true
    }

    /**
     * Ends this service's connection: cancels every pending selection and releases the legacy connection
     * and the modular session (subscription, command queue and socket).
     *
     * Returns after the release; calling it again is a no-op.
     */
    suspend fun disconnect() {
        synchronized(lock) { ++selection }
        transitions.withLock { releaseAllLocked() }
    }

    /** Ends the service's connections for good: like [disconnect], and later requests are dropped. */
    suspend fun stop() {
        synchronized(lock) {
            stopped = true
            ++selection
        }
        transitions.withLock { releaseAllLocked() }
    }

    private suspend fun switchToModular(macAddress: String, request: Long, fromSystemEvent: Boolean) {
        transitions.withLock {
            if (!isCurrent(request)) return
            if (!releaseLegacySafely()) return
            if (!isCurrent(request)) return
            if (!isClosedMode()) return
            takeModularOwnership()
            if (!isCurrent(request)) return
            modular.requestSavedDeviceOpen(macAddress, fromSystemEvent = fromSystemEvent)
        }
    }

    private suspend fun switchToLegacy(macAddress: String, request: Long) {
        transitions.withLock {
            if (!isCurrent(request)) return
            releaseLegacySafely()
            if (modularSessionOpen) {
                modular.disconnectSession()
                modularSessionOpen = false
            }
            modularActive = false
            if (!isCurrent(request)) return
            onLegacySurfacesAcquired()
            legacy.connect(macAddress)
        }
    }

    private suspend fun releaseAllLocked() {
        releaseLegacySafely()
        if (modularSessionOpen) {
            modular.disconnectSession()
            modularSessionOpen = false
        }
        modularActive = false
    }

    /**
     * Releases the legacy connection and reports a failure instead of throwing it away. Returns false
     * when the release failed: the modular session must not open over a legacy connection that may
     * still hold its socket.
     */
    private suspend fun releaseLegacySafely(): Boolean = try {
        legacy.release()
        true
    } catch (cancellation: CancellationException) {
        throw cancellation
    } catch (failure: Exception) {
        onLegacyReleaseFailure(failure)
        false
    }

    /**
     * Runs after the legacy release finished: only now do the shared surfaces move to the modular
     * presenter, and the modular session becomes the owner of the connection.
     */
    private suspend fun takeModularOwnership() {
        onLegacySurfacesReleased()
        modularSessionOpen = true
        modularActive = true
    }

    private fun isCurrent(request: Long): Boolean = synchronized(lock) { selection == request }
}

/**
 * Whether the service reports a connected device for the shared `DeviceService.isConnected`.
 *
 * The backend that owns the connection decides: while the modular session owns it the closed-mode
 * preference is irrelevant, so switching the preference off during an active session still follows
 * Reconnecting/Failed of that session; a stale legacy flag cannot win while modular owns the link.
 */
internal fun connectionConnected(
    modularOwnsConnection: Boolean,
    modularReady: Boolean,
    legacyConnected: Boolean,
): Boolean = if (modularOwnsConnection) modularReady else legacyConnected
