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
 * would let the old RFCOMM connect race the modular socket. Every awaited continuation re-checks the
 * selection generation, so a superseded selection never opens its socket. A legacy selection waits for
 * the modular session (subscription, command queue and socket) to be released first.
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

    /** True once this service selected the closed mode; the legacy surfaces and `_isConnected` follow it. */
    @Volatile
    var modularUsed: Boolean = false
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
        }
    }

    private suspend fun switchToModular(macAddress: String, request: Long) {
        transitions.withLock {
            if (!isCurrent(request)) return
            onLegacySurfacesReleased()
            legacy.release()
            if (!isCurrent(request)) return
            modularSessionOpen = true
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
            if (!isCurrent(request)) return
            onLegacySurfacesAcquired()
            legacy.connect(macAddress)
        }
    }

    private fun isCurrent(request: Long): Boolean = synchronized(lock) { selection == request }
}
