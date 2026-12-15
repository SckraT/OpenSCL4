package com.oppzippy.openscq30.features.soundcoredevice.service

import javax.inject.Inject
import javax.inject.Singleton

/**
 * The process-wide gate through which the app-scoped `AutoConnectCoordinator` hands a presence or
 * SystemOpen request to the running `DeviceService`'s serialized connection handover.
 *
 * The legacy connection belongs to the running service, so only its [DeviceServiceConnections] can
 * release it and invalidate the pending request on disconnect, a new selection or a stop. The service
 * registers the handover for its lifetime; the coordinator's SystemOpen does not open anything itself
 * when a service took the request — the handover waits for the legacy release, re-checks the closed
 * mode and selection, and then asks the coordinator for the saved-device open. Without a registered
 * service there is no legacy connection to release and the coordinator opens the target directly.
 */
@Singleton
class LegacyConnectionGate @Inject constructor() {
    private val lock = Any()
    private var owner: Any? = null
    private var submit: ((String) -> Boolean)? = null

    /** Registers the handover of [owner]; the newest service wins. */
    fun install(owner: Any, submitPresenceOpen: (String) -> Boolean) {
        synchronized(lock) {
            this.owner = owner
            this.submit = submitPresenceOpen
        }
    }

    /** Removes the registration when it still belongs to [owner]; a newer service is left alone. */
    fun remove(owner: Any) {
        synchronized(lock) {
            if (this.owner === owner) {
                this.owner = null
                this.submit = null
            }
        }
    }

    /**
     * Hands a presence request for a saved device to the registered service.
     *
     * Returns true when a service took the request (whether it opens the target is decided by its
     * serialized handover); false when no service is registered and the coordinator should open the
     * target itself.
     */
    fun submitPresenceOpen(macAddress: String): Boolean {
        val submit = synchronized(lock) { this.submit } ?: return false
        return submit(macAddress)
    }
}
