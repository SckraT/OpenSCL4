package com.oppzippy.openscq30.features.phonelink

import java.util.Locale

/** Whether this phone currently has a Bluetooth link to a device. */
enum class PhoneBluetoothLink { Linked, NotLinked, Unknown }

/** Why the phone link can or cannot be observed right now. */
enum class BluetoothAccess { Ready, Off, PermissionDenied, Unsupported, Unknown }

/**
 * Raw phone-link signals: a profile scan seed, live ACL events and confirmed physical disconnects.
 *
 * An empty observation set means no link was observed, which is not the same fact as a confirmed
 * disconnect. [disconnectedAddresses] holds addresses Android explicitly reported as physically
 * disconnected (ACTION_ACL_DISCONNECTED) until a later positive observation or a reset; an old Ready
 * revision of the app session never clears it. That confirmed fact has one answer everywhere: the
 * reducer removes the address from both observed links and the controlled session address, so it is
 * [PhoneBluetoothLink.NotLinked], and [phoneLinkBlocksControl] blocks control for it.
 */
data class PhoneLinkSignals(
    val access: BluetoothAccess = BluetoothAccess.Unknown,
    val profileAddresses: Set<String> = emptySet(),
    val aclAddresses: Set<String> = emptySet(),
    val disconnectedAddresses: Set<String> = emptySet(),
)

/**
 * The effective phone link. [linkedAddresses] contains only addresses observed by a profile scan or ACL event.
 * [controlledAddress] is an address with an active app session: it corroborates a link but does not claim one was
 * observed, so it is reported as [PhoneBluetoothLink.Unknown] rather than [PhoneBluetoothLink.Linked]. A confirmed
 * physical disconnect removes the address from both sets, so [linkOf] reports [PhoneBluetoothLink.NotLinked].
 */
data class PhoneLinkSnapshot(
    val access: BluetoothAccess,
    val linkedAddresses: Set<String>,
    val controlledAddress: String? = null,
) {
    fun linkOf(macAddress: String): PhoneBluetoothLink {
        val mac = canonicalMacAddress(macAddress)
        return when {
            access != BluetoothAccess.Ready -> PhoneBluetoothLink.Unknown
            mac in linkedAddresses -> PhoneBluetoothLink.Linked
            mac == controlledAddress -> PhoneBluetoothLink.Unknown
            else -> PhoneBluetoothLink.NotLinked
        }
    }
}

/**
 * Whether the phone's observed Bluetooth link forbids controlling [address].
 *
 * A known Bluetooth off, missing permission or unsupported radio blocks writes, and so does an
 * explicit physical disconnect of [address]: that confirmed event is never neutralised by a last
 * published Ready revision ([liveSession]), by an empty observation set or by a scan that could not
 * observe the link ([BluetoothAccess.Unknown]). An unknown adapter state or a transiently empty
 * profile/ACL observation without an explicit disconnect does not claim `NotLinked`. A live app
 * session ([liveSession]) corroborates the link only for a non-empty observation that omits the
 * device; a non-empty ready observation without the device blocks.
 */
fun phoneLinkBlocksControl(signals: PhoneLinkSignals, address: String?, liveSession: Boolean = false): Boolean {
    if (address == null) return false
    val target = canonicalMacAddress(address)
    return when (signals.access) {
        BluetoothAccess.Off, BluetoothAccess.PermissionDenied, BluetoothAccess.Unsupported -> true

        BluetoothAccess.Unknown ->
            // No observation is not evidence that the link is gone, but a confirmed disconnect of
            // this address stays a blocking fact while the link cannot be observed.
            signals.disconnectedAddresses.any { canonicalMacAddress(it) == target }

        BluetoothAccess.Ready -> {
            if (signals.disconnectedAddresses.any { canonicalMacAddress(it) == target }) {
                // A confirmed physical disconnect is a separate fact from the app session's last Ready;
                // it blocks even when no profile or ACL observation is present.
                return true
            }
            if (signals.profileAddresses.isEmpty() && signals.aclAddresses.isEmpty()) {
                // A transiently empty observation is not evidence that the link is gone.
                return false
            }
            val snapshot = PhoneLinkReducer.reduce(
                access = signals.access,
                profileAddresses = signals.profileAddresses,
                aclAddresses = signals.aclAddresses,
                controlledAddress = address.takeIf { liveSession },
                disconnectedAddresses = signals.disconnectedAddresses,
            )
            snapshot.linkOf(address) == PhoneBluetoothLink.NotLinked
        }
    }
}

object PhoneLinkReducer {
    fun reduce(
        access: BluetoothAccess,
        profileAddresses: Collection<String>,
        aclAddresses: Collection<String>,
        controlledAddress: String?,
        disconnectedAddresses: Collection<String> = emptySet(),
    ): PhoneLinkSnapshot {
        val controlled = controlledAddress?.let(::canonicalMacAddress)
        if (access != BluetoothAccess.Ready) {
            return PhoneLinkSnapshot(access, emptySet(), controlled)
        }
        val disconnected = disconnectedAddresses.mapTo(mutableSetOf(), ::canonicalMacAddress)
        val linkedAddresses = buildSet {
            profileAddresses.mapTo(this) { canonicalMacAddress(it) }
            aclAddresses.mapTo(this) { canonicalMacAddress(it) }
            removeAll(disconnected)
        }
        // A confirmed physical disconnect is positive evidence of NotLinked, including for an address
        // the app still controls; only an unobserved controlled address stays Unknown.
        val activeControl = controlled?.takeUnless { it in disconnected }
        return PhoneLinkSnapshot(access, linkedAddresses, activeControl)
    }
}

internal fun canonicalMacAddress(macAddress: String): String = macAddress.trim().lowercase(Locale.ROOT)
