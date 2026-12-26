package com.oppzippy.openscq30.features.phonelink

/** The phone-link gate result for one published modular state. */
internal data class PhoneLinkFreshness(val blocked: Boolean, val needsFreshSync: Boolean)

/**
 * Keeps a modular session blocked after the phone's Bluetooth link returns until
 * a fresh confirmed state replaces every state seen while the link was gone.
 *
 * Callers pass an opaque ready identity: a monotonic sequence or the identity of a
 * confirmed Ready snapshot. A lost state during an in-progress reconnect stays gated;
 * the caller requests one reconnect for that stale interval.
 */
internal class PhoneLinkFreshnessGate {
    private var staleIdentity: Any? = null
    private var staleScope: Any? = null

    @Synchronized
    fun update(
        physicallyBlocked: Boolean,
        identity: Any?,
        ready: Boolean,
        scope: Any? = null,
    ): PhoneLinkFreshness {
        if (physicallyBlocked) {
            staleIdentity = identity ?: staleIdentity ?: NO_READY
            staleScope = scope
            return PhoneLinkFreshness(blocked = true, needsFreshSync = false)
        }
        val stale = staleIdentity ?: return PhoneLinkFreshness(blocked = false, needsFreshSync = false)
        if (scope != staleScope) {
            if (scope == null) {
                // No controlled target is not gated, but the stale marker of the previous target is kept:
                // selecting that address again must still wait for a fresh identity.
                return PhoneLinkFreshness(blocked = false, needsFreshSync = false)
            }
            // A loss of another device's link does not require a fresh synchronization of this target.
            staleIdentity = null
            staleScope = null
            return PhoneLinkFreshness(blocked = false, needsFreshSync = false)
        }
        if (ready && identity != null && identity != stale) {
            staleIdentity = null
            staleScope = null
            return PhoneLinkFreshness(blocked = false, needsFreshSync = false)
        }
        return PhoneLinkFreshness(blocked = true, needsFreshSync = true)
    }

    @Synchronized
    fun reset() {
        staleIdentity = null
        staleScope = null
    }

    private companion object {
        val NO_READY = Any()
    }
}

/**
 * One phone-link control gate; each owner (`DeviceService`, `OpenSCQ30RootViewModel`,
 * `ModularPilotViewModel` and `ModularPilotSurfacePresenter`) holds its own instance over the
 * shared monitor snapshot.
 *
 * The phone's observed link decides [phoneLinkBlocksControl], and a lost link keeps
 * control blocked until a fresh ready identity is published after the link returns.
 */
internal class PhoneLinkControlGate {
    private val freshness = PhoneLinkFreshnessGate()

    @Synchronized
    fun update(
        signals: PhoneLinkSignals,
        address: String?,
        liveSession: Boolean,
        identity: Any?,
        ready: Boolean,
    ): PhoneLinkFreshness {
        val physicallyBlocked = phoneLinkBlocksControl(signals, address, liveSession)
        val freshness = freshness.update(
            physicallyBlocked = physicallyBlocked,
            identity = identity,
            ready = ready,
            scope = address?.let(::canonicalMacAddress),
        )
        PhoneLinkGateDiagnostics.observe(
            PhoneLinkGateObservation(
                blocked = freshness.blocked,
                physicalBlocked = physicallyBlocked,
                needsFreshSync = freshness.needsFreshSync,
                access = signals.access,
                profileAddressesEmpty = signals.profileAddresses.isEmpty(),
                aclAddressesEmpty = signals.aclAddresses.isEmpty(),
            ),
        )
        return freshness
    }

    @Synchronized
    fun reset() {
        freshness.reset()
        PhoneLinkGateDiagnostics.reset()
    }
}
