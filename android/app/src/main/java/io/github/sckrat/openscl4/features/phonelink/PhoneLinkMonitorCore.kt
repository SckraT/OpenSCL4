package io.github.sckrat.openscl4.features.phonelink

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * The stateful part of [AndroidPhoneLinkMonitor], kept free of Android types so the adapter wiring can be tested on
 * the JVM. It merges profile scans, classic-profile proxies and live Bluetooth events, and drops its current
 * observations when Bluetooth access is not ready.
 *
 * An ACL disconnect is kept as an explicit physical fact in [PhoneLinkSignals.disconnectedAddresses] until a later
 * positive observation of the same address or a reset, so an empty snapshot or a still-published Ready revision of
 * the app session cannot hide the loss. [PhoneLinkSignals.audioDisconnectedAddresses] remembers loss of the last
 * active audio profile through adapter changes. Positive audio events and fresh profile observations can clear it.
 */
internal class PhoneLinkMonitorCore {
    private val state = MutableStateFlow(PhoneLinkSignals())
    val snapshot: StateFlow<PhoneLinkSignals> = state.asStateFlow()

    private val aclAddresses = mutableSetOf<String>()
    private val classicAddresses = mutableMapOf<Int, Set<String>>()
    private val disconnectedAddresses = mutableSetOf<String>()
    private val audioDisconnectedAddresses = mutableSetOf<String>()
    private val audioLossEpochs = mutableMapOf<String, Long>()
    private val audioAddressesToReobserve = mutableSetOf<String>()
    private val reportedAudioProfiles = mutableSetOf<Int>()
    private val audioConnections = mutableMapOf<Int, MutableMap<String, AudioConnection>>()
    private var gattAddresses: Set<String> = emptySet()
    private var access = BluetoothAccess.Unknown

    private enum class AudioConnection { Observed, Connected, Disconnected }

    fun start() {
        clear()
        access = BluetoothAccess.Unknown
        publish()
    }

    fun stop() {
        clear()
        audioAddressesToReobserve.clear()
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

    /** The caller closed all previous profile proxies before requesting new ones. */
    fun onNewProfileSubscription() {
        classicAddresses.clear()
        audioConnections.clear()
        reportedAudioProfiles.clear()
        audioAddressesToReobserve += audioDisconnectedAddresses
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
        if (!access.canReadAudioProfiles()) return
        val firstReport = reportedAudioProfiles.add(profile)
        val connections = audioConnections.getOrPut(profile) { mutableMapOf() }
        val observed = addresses.map(::canonicalMacAddress).filterTo(mutableSetOf()) { address ->
            connections[address] != AudioConnection.Disconnected
        }
        // The other profile can disconnect before this proxy delivers its first snapshot. A proxy we already
        // read needs a new subscription or a connection event to override a confirmed loss.
        val restored = observed.filterTo(mutableSetOf()) { address ->
            address in audioAddressesToReobserve ||
                (
                    firstReport && address in audioDisconnectedAddresses && connections[address] == null &&
                        audioConnections.values.any { it[address] == AudioConnection.Disconnected }
                    )
        }
        audioDisconnectedAddresses -= restored
        audioAddressesToReobserve -= restored
        val normalized = observed - audioDisconnectedAddresses
        for (address in normalized) connections.putIfAbsent(address, AudioConnection.Observed)
        classicAddresses[profile] = normalized
        disconnectedAddresses -= normalized
        publish()
    }

    fun onProfileDisconnected(profile: Int) {
        classicAddresses.remove(profile)
        publish()
    }

    fun onAudioProfileConnected(profile: Int, address: String) {
        if (access == BluetoothAccess.Off) return
        val normalized = canonicalMacAddress(address)
        audioConnections.getOrPut(profile) { mutableMapOf() }[normalized] = AudioConnection.Connected
        disconnectedAddresses -= normalized
        audioDisconnectedAddresses -= normalized
        audioAddressesToReobserve -= normalized
        publish()
    }

    fun onAudioProfileDisconnecting(profile: Int, address: String) {
        if (access == BluetoothAccess.Off) return
        // A transition out of Connected can supply history even before a proxy is available.
        val connections = audioConnections.getOrPut(profile) { mutableMapOf() }
        val normalized = canonicalMacAddress(address)
        if (!connections.isActive(normalized)) connections[normalized] = AudioConnection.Observed
    }

    fun onAudioProfileDisconnected(profile: Int, address: String, previouslyConnected: Boolean) {
        if (access == BluetoothAccess.Off) return
        val normalized = canonicalMacAddress(address)
        val connections = audioConnections.getOrPut(profile) { mutableMapOf() }
        val previous = connections.put(normalized, AudioConnection.Disconnected)
        classicAddresses[profile] = classicAddresses[profile].orEmpty() - normalized
        val wasActive = previouslyConnected || previous == AudioConnection.Observed ||
            previous == AudioConnection.Connected
        if (wasActive && audioConnections.values.none { it.isActive(normalized) }) {
            audioAddressesToReobserve -= normalized
            if (audioDisconnectedAddresses.add(normalized)) {
                audioLossEpochs[normalized] = (audioLossEpochs[normalized] ?: 0L) + 1L
            }
        }
        publish()
    }

    private fun Map<String, AudioConnection>.isActive(address: String): Boolean =
        this[address] == AudioConnection.Observed || this[address] == AudioConnection.Connected

    private fun removeObserved(address: String) {
        aclAddresses -= address
        gattAddresses = gattAddresses - address
        for (profile in classicAddresses.keys.toList()) {
            val remaining = classicAddresses.getValue(profile) - address
            if (remaining.isEmpty()) classicAddresses.remove(profile) else classicAddresses[profile] = remaining
        }
        for (connections in audioConnections.values) {
            // The ACL is gone. Keep the profile history for the terminal audio events Android may send next.
            connections.replace(address, AudioConnection.Connected, AudioConnection.Observed)
        }
    }

    private fun clear() {
        clearObservations()
        audioConnections.clear()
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
                audioDisconnectedAddresses = audioDisconnectedAddresses.toSet(),
                audioLossEpochs = audioLossEpochs.toMap(),
            )
            return
        }
        val profileAddresses = buildSet {
            addAll(gattAddresses)
            classicAddresses.values.forEach { addAll(it) }
            audioConnections.values.forEach { connections ->
                connections.forEach { (address, state) ->
                    if (state == AudioConnection.Connected) add(address)
                }
            }
        }
        state.value = PhoneLinkSignals(
            access = access,
            profileAddresses = profileAddresses,
            aclAddresses = aclAddresses.toSet(),
            disconnectedAddresses = disconnectedAddresses.toSet(),
            audioDisconnectedAddresses = audioDisconnectedAddresses.toSet(),
            audioLossEpochs = audioLossEpochs.toMap(),
        )
    }
}
