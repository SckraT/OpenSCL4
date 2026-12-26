package com.oppzippy.openscq30.features.phonelink

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * The stateful part of [AndroidPhoneLinkMonitor], kept free of Android types so the adapter wiring can be tested on
 * the JVM. It merges profile scans, classic-profile proxies and ACL broadcasts, and drops its current observations
 * when Bluetooth access is not ready, while keeping a confirmed physical disconnect until a positive observation or
 * an explicit reset.
 *
 * An ACL disconnect is kept as an explicit physical fact in [PhoneLinkSignals.disconnectedAddresses] until a later
 * positive observation of the same address or a reset, so an empty snapshot or a still-published Ready revision of
 * the app session cannot hide the loss.
 */
internal class PhoneLinkMonitorCore {
    private val state = MutableStateFlow(PhoneLinkSignals())
    val snapshot: StateFlow<PhoneLinkSignals> = state.asStateFlow()

    private val aclAddresses = mutableSetOf<String>()
    private val classicAddresses = mutableMapOf<Int, Set<String>>()
    private val disconnectedAddresses = mutableSetOf<String>()
    private var gattAddresses: Set<String> = emptySet()
    private var access = BluetoothAccess.Unknown

    fun start() {
        clear()
        access = BluetoothAccess.Unknown
        publish()
    }

    fun stop() {
        clear()
        publish()
    }

    fun onAclConnected(address: String) {
        val normalized = canonicalMacAddress(address)
        disconnectedAddresses -= normalized
        aclAddresses += normalized
        publish()
    }

    fun onAclDisconnected(address: String) {
        val normalized = canonicalMacAddress(address)
        removeObserved(normalized)
        disconnectedAddresses += normalized
        publish()
    }

    fun onAdapterOff() {
        clear()
        access = BluetoothAccess.Off
        publish()
    }

    fun onAdapterOn() {
        clear()
        access = BluetoothAccess.Unknown
        publish()
    }

    fun applyScan(access: BluetoothAccess, gattAddresses: Collection<String>) {
        this.access = access
        if (access == BluetoothAccess.Ready) {
            this.gattAddresses = gattAddresses.mapTo(mutableSetOf(), ::canonicalMacAddress)
            disconnectedAddresses -= this.gattAddresses
        } else {
            // A scan that could not observe the link drops its observations but keeps the confirmed
            // physical disconnects; only a positive observation of an address or an explicit reset
            // (start/stop/adapter off) clears them.
            clearObservations()
        }
        publish()
    }

    fun onProfileDevices(profile: Int, addresses: Collection<String>) {
        val normalized = addresses.mapTo(mutableSetOf(), ::canonicalMacAddress)
        classicAddresses[profile] = normalized
        disconnectedAddresses -= normalized
        publish()
    }

    fun onProfileDisconnected(profile: Int) {
        classicAddresses.remove(profile)
        publish()
    }

    private fun removeObserved(address: String) {
        aclAddresses -= address
        gattAddresses = gattAddresses - address
        for (profile in classicAddresses.keys.toList()) {
            val remaining = classicAddresses.getValue(profile) - address
            if (remaining.isEmpty()) classicAddresses.remove(profile) else classicAddresses[profile] = remaining
        }
    }

    private fun clear() {
        clearObservations()
        disconnectedAddresses.clear()
    }

    private fun clearObservations() {
        aclAddresses.clear()
        classicAddresses.clear()
        gattAddresses = emptySet()
    }

    private fun publish() {
        if (access != BluetoothAccess.Ready) {
            state.value = PhoneLinkSignals(
                access = access,
                disconnectedAddresses = disconnectedAddresses.toSet(),
            )
            return
        }
        val profileAddresses = buildSet {
            addAll(gattAddresses)
            classicAddresses.values.forEach { addAll(it) }
        }
        state.value = PhoneLinkSignals(
            access = access,
            profileAddresses = profileAddresses,
            aclAddresses = aclAddresses.toSet(),
            disconnectedAddresses = disconnectedAddresses.toSet(),
        )
    }
}
