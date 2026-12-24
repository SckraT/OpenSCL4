package com.oppzippy.openscq30.features.phonelink

import java.util.Locale

/** Whether this phone currently has a Bluetooth link to a device. */
enum class PhoneBluetoothLink { Linked, NotLinked, Unknown }

/** Why the phone link can or cannot be observed right now. */
enum class BluetoothAccess { Ready, Off, PermissionDenied, Unsupported, Unknown }

/** Raw phone-link signals: a profile scan seed and live ACL events. */
data class PhoneLinkSignals(
    val access: BluetoothAccess = BluetoothAccess.Unknown,
    val profileAddresses: Set<String> = emptySet(),
    val aclAddresses: Set<String> = emptySet(),
)

/**
 * The effective phone link. [linkedAddresses] contains only addresses observed by a profile scan or ACL event.
 * [controlledAddress] is an address with an active app session: it corroborates a link but does not claim one was
 * observed, so it is reported as [PhoneBluetoothLink.Unknown] rather than [PhoneBluetoothLink.Linked].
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
 * A known Bluetooth off, missing permission or unsupported radio blocks writes. An
 * unknown adapter state or a transiently empty profile/ACL observation does not
 * claim `NotLinked`, and a live RFCOMM session of this address ([liveSession])
 * corroborates the link like the shared link snapshot does; a ready adapter whose
 * non-empty observations omit the device without a live session blocks.
 */
fun phoneLinkBlocksControl(signals: PhoneLinkSignals, address: String?, liveSession: Boolean = false): Boolean {
    if (address == null) return false
    return when (signals.access) {
        BluetoothAccess.Off, BluetoothAccess.PermissionDenied, BluetoothAccess.Unsupported -> true

        BluetoothAccess.Unknown -> false

        BluetoothAccess.Ready -> {
            if (signals.profileAddresses.isEmpty() && signals.aclAddresses.isEmpty()) {
                // A transiently empty observation is not evidence that the link is gone.
                return false
            }
            val snapshot = PhoneLinkReducer.reduce(
                access = signals.access,
                profileAddresses = signals.profileAddresses,
                aclAddresses = signals.aclAddresses,
                controlledAddress = address.takeIf { liveSession },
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
    ): PhoneLinkSnapshot {
        val controlled = controlledAddress?.let(::canonicalMacAddress)
        if (access != BluetoothAccess.Ready) {
            return PhoneLinkSnapshot(access, emptySet(), controlled)
        }
        val linkedAddresses = buildSet {
            profileAddresses.mapTo(this) { canonicalMacAddress(it) }
            aclAddresses.mapTo(this) { canonicalMacAddress(it) }
        }
        return PhoneLinkSnapshot(access, linkedAddresses, controlled)
    }
}

internal fun canonicalMacAddress(macAddress: String): String = macAddress.trim().lowercase(Locale.ROOT)
