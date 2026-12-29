package com.oppzippy.openscq30.features.autoconnect

import com.oppzippy.openscq30.features.phonelink.canonicalMacAddress
import com.oppzippy.openscq30.lib.wrapper.PairedDevice
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive

/** Admits eligible OS events and starts DeviceService for their saved devices. */
internal class AutoConnectEventRouter(
    private val isAutoConnectEnabled: () -> Boolean,
    private val associatedAddresses: () -> List<String>,
    private val savedDevices: suspend () -> List<PairedDevice>,
    val observationSequence: () -> Long,
    private val connect: (String, Long) -> Boolean,
) {
    private val startedAddresses = mutableSetOf<String>()

    /** Connects a device on its ACL broadcast, also when it was started before: the broadcast means it reconnected. */
    suspend fun handleConnectedDevice(macAddress: String, observedAt: Long = observationSequence()) {
        if (!isAutoConnectEnabled()) return
        if (!isEligible(macAddress)) return
        if (!isAutoConnectEnabled()) return
        start(macAddress, observedAt)
    }

    /**
     * Connects a device whose A2DP or HEADSET profile connected, unless it was started already.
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
        candidates.filterNot { canonicalMacAddress(it) in startedAddresses }.forEach { start(it, observedAt) }
    }

    private fun start(macAddress: String, observedAt: Long) {
        // Marked only once started: a failed start leaves the device to the next report.
        if (connect(macAddress, observedAt)) startedAddresses += canonicalMacAddress(macAddress)
    }

    private suspend fun isEligible(macAddress: String): Boolean = AutoConnectCandidates.resolve(
        connectedAddresses = listOf(macAddress),
        associatedAddresses = associatedAddresses(),
        savedDevices = savedDevices(),
    ).isNotEmpty()
}
