package com.oppzippy.openscq30.features.phonelink

/** The phone-link gate result for one published modular state. */
internal data class PhoneLinkFreshness(val blocked: Boolean, val needsFreshSync: Boolean)

/**
 * Keeps a modular session blocked after the phone's Bluetooth link returns until
 * a fresh confirmed snapshot replaces every snapshot seen while the link was gone.
 *
 * The pilot sequence belongs to the coordinator and never restarts, so a Ready
 * snapshot is fresh only when its sequence is newer than the last state observed
 * while the phone link was blocked. A lost state during an in-progress reconnect
 * stays gated; the caller requests one reconnect for that stale interval.
 */
internal class PhoneLinkFreshnessGate {
    private var staleSequence: Long? = null

    @Synchronized
    fun update(physicallyBlocked: Boolean, sequence: Long, ready: Boolean): PhoneLinkFreshness {
        if (physicallyBlocked) {
            staleSequence = sequence
            return PhoneLinkFreshness(blocked = true, needsFreshSync = false)
        }
        val stale = staleSequence ?: return PhoneLinkFreshness(blocked = false, needsFreshSync = false)
        if (ready && sequence > stale) {
            staleSequence = null
            return PhoneLinkFreshness(blocked = false, needsFreshSync = false)
        }
        return PhoneLinkFreshness(blocked = true, needsFreshSync = true)
    }

    @Synchronized
    fun reset() {
        staleSequence = null
    }
}
