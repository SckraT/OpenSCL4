package com.oppzippy.openscq30.features.soundcoredevice.service

import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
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
 * would let the old RFCOMM connect race the modular socket. A presence/SystemOpen request reaches the
 * same handover through [LegacyConnectionGate] and [prepareModularOpenForPresence]. Every awaited
 * continuation re-checks the selection generation, so a superseded selection never opens its socket.
 * A legacy selection waits for the modular session (subscription, command queue and socket) to be
 * released first. The shared surfaces move to the modular presenter only after the legacy release
 * finished.
 *
 * [disconnect] supersedes every pending selection and returns only after both backends released what
 * they held; `DeviceService` calls it for ACTION_DISCONNECT and on destroy.
 */
internal class DeviceServiceConnections(
    private val legacy: DeviceConnectionController,
    private val modular: AutoConnectCoordinator,
    private val isClosedMode: () -> Boolean,
    private val scope: CoroutineScope,
    private val onLegacySurfacesReleased: suspend () -> Unit = {},
    private val onLegacySurfacesAcquired: () -> Unit = {},
) {
    private val lock = Any()
    private val transitions = Mutex()

    /** Bumped by every selection and disconnect; an awaited continuation compares it. */
    private var selection = 0L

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
        val request = synchronized(lock) { ++selection }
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
        scope.launch { switchToModular(macAddress, request) }
    }

    /**
     * Awaits the legacy release and hands the shared surfaces over before a presence event opens a
     * saved target. Reached through [LegacyConnectionGate] from the coordinator's event loop, so it runs
     * on this handover's serialized scope without taking the transition mutex: the coordinator may be
     * awaited by a transition (disconnect or switch back) that the gate must not block.
     */
    suspend fun prepareModularOpenForPresence() {
        scope.launch { prepareModularOpen() }.join()
    }

    /**
     * Ends this service's connection: cancels every pending selection and releases the legacy connection
     * and the modular session (subscription, command queue and socket).
     *
     * Returns after the release; calling it again is a no-op.
     */
    suspend fun disconnect() {
        synchronized(lock) { ++selection }
        transitions.withLock {
            legacy.release()
            if (modularSessionOpen) {
                modular.disconnectSession()
                modularSessionOpen = false
            }
            modularActive = false
        }
    }

    private suspend fun switchToModular(macAddress: String, request: Long) {
        transitions.withLock {
            if (!isCurrent(request)) return
            legacy.release()
            if (!isCurrent(request)) return
            takeModularOwnership()
            if (!isCurrent(request)) return
            modular.requestSavedDeviceOpen(macAddress)
        }
    }

    private suspend fun switchToLegacy(macAddress: String, request: Long) {
        transitions.withLock {
            if (!isCurrent(request)) return
            legacy.release()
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

    /**
     * The presence path has no selection generation; it releases the legacy connection and only then
     * hands the shared surfaces and the connection ownership to the modular session.
     */
    private suspend fun prepareModularOpen() {
        legacy.release()
        takeModularOwnership()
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
