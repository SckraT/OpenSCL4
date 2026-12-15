package com.oppzippy.openscq30.features.soundcoredevice.service

import javax.inject.Inject
import javax.inject.Singleton

/**
 * The process-wide gate that lets any trigger wait for the release of the legacy connection before
 * the modular session opens its socket.
 *
 * The legacy connection belongs to the running `DeviceService`, which registers its
 * [DeviceServiceConnections] here for its lifetime. The app-scoped `AutoConnectCoordinator` awaits
 * [releaseLegacy] before it opens a saved target for a presence/SystemOpen event; a manual selection
 * reaches the same handover through [DeviceServiceConnections.select]. Without a registered service
 * there is no legacy connection to release and the call is a no-op.
 */
@Singleton
class LegacyConnectionGate @Inject constructor() {
    private val lock = Any()
    private var owner: Any? = null
    private var release: (suspend () -> Unit)? = null

    /** Registers the release of the legacy connection owned by [owner]; the newest service wins. */
    fun install(owner: Any, release: suspend () -> Unit) {
        synchronized(lock) {
            this.owner = owner
            this.release = release
        }
    }

    /** Removes the registration when it still belongs to [owner]; a newer service is left alone. */
    fun remove(owner: Any) {
        synchronized(lock) {
            if (this.owner === owner) {
                this.owner = null
                this.release = null
            }
        }
    }

    /** Awaits the release of the legacy connection of the running service, if any. */
    suspend fun releaseLegacy() {
        val release = synchronized(lock) { this.release } ?: return
        release()
    }
}
