package io.github.sckrat.openscl4.features.autoconnect

import io.github.sckrat.openscl4.features.phonelink.canonicalMacAddress
import io.github.sckrat.openscl4.lib.wrapper.PairedDevice
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive

/** Admits eligible OS events and starts DeviceService for their saved devices. */
internal class AutoConnectEventRouter(
    private val isAutoConnectEnabled: () -> Boolean,
    private val associatedAddresses: () -> List<String>,
    private val savedDevices: suspend () -> List<PairedDevice>,
    val observationSequence: () -> Long,
    private val isObservationBlocked: (String, Long) -> Boolean = { _, _ -> false },
    private val connect: (String, Long) -> Boolean,
) {
    private val startedObservations = mutableMapOf<String, Long>()

    /** Connects a device on its ACL broadcast, also when it was started before: the broadcast means it reconnected. */
    suspend fun handleConnectedDevice(macAddress: String, observedAt: Long = observationSequence()) {
        if (!isAutoConnectEnabled()) return
        if (!isEligible(macAddress)) return
        if (!isAutoConnectEnabled()) return
        start(macAddress, observedAt)
    }

    /**
     * Connects a device whose A2DP or HEADSET profile connected, unless it already has a current start.
     *
     * This continues the start reconcile for a device whose profiles came up after it read them, which is what happens
     * when a presence event starts the service before the profiles connect. It never starts a device twice: the
     * profiles of a device that its ACL broadcast started connect right after it.
     */
    suspend fun handleConnectedProfile(macAddress: String, observedAt: Long = observationSequence()) =
        reconcileConnectedDevices(listOf(macAddress), observedAt)

    /**
     * Connects devices that were already connected when autoconnect started. Each profile reports separately and a
     * device connecting meanwhile is started by its broadcast, so a device is connected at most once however many
     * reports list it.
     */
    suspend fun reconcileConnectedDevices(connectedAddresses: List<String>, observedAt: Long = observationSequence()) {
        if (!isAutoConnectEnabled()) return
        val candidates = AutoConnectCandidates.resolve(
            connectedAddresses = connectedAddresses,
            associatedAddresses = associatedAddresses(),
            savedDevices = savedDevices(),
        )
        currentCoroutineContext().ensureActive()
        if (!isAutoConnectEnabled()) return
        candidates
            .filter { address ->
                val previous = startedObservations[canonicalMacAddress(address)]
                // Android can deliver a foreground start after the coordinator has accepted a Disconnect.
                // When that invalidates the first observation, a fresh profile can request a new start.
                previous == null || (observedAt > previous && isObservationBlocked(address, previous))
            }.forEach { start(it, observedAt) }
    }

    private fun start(macAddress: String, observedAt: Long) {
        if (connect(macAddress, observedAt)) {
            val address = canonicalMacAddress(macAddress)
            startedObservations[address] = maxOf(observedAt, startedObservations[address] ?: observedAt)
        }
    }

    private suspend fun isEligible(macAddress: String): Boolean = AutoConnectCandidates.resolve(
        connectedAddresses = listOf(macAddress),
        associatedAddresses = associatedAddresses(),
        savedDevices = savedDevices(),
    ).isNotEmpty()
}
