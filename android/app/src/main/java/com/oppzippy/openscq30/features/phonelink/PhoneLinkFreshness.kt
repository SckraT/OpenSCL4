package com.oppzippy.openscq30.features.phonelink

import com.oppzippy.openscq30.features.modular.ModularPilotConnection
import com.oppzippy.openscq30.features.modular.ModularSessionToken

/** The phone-link gate result for one published modular state. */
internal data class PhoneLinkFreshness(val blocked: Boolean, val needsFreshSync: Boolean)

/**
 * The identity of one confirmed snapshot: the session that produced it and the revision it carries.
 *
 * Republishing the same view under a new surface sequence keeps this identity, while a fresh
 * synchronization changes it.
 */
internal data class PhoneLinkConfirmedIdentity(val sessionToken: ModularSessionToken?, val revision: Long)

/**
 * The session revision observed when the phone link returned.
 *
 * While the gate still needs a fresh synchronization, a republished confirmed snapshot keeps the
 * identity and advances the sequence, so the owner requests the reopen again for the new sequence; a
 * changed identity means the coordinator already publishes a fresh state and the request is not
 * repeated. If the coordinator is already recovering, its attempt covers the returned link and
 * owns the remaining window.
 */
internal data class PhoneLinkReopenRequest(val identity: PhoneLinkConfirmedIdentity, val sequence: Long)

internal fun PhoneLinkReopenRequest?.onPhoneLinkReturn(
    connection: ModularPilotConnection,
    identity: PhoneLinkConfirmedIdentity,
    sequence: Long,
    requestReopen: () -> Unit,
): PhoneLinkReopenRequest {
    val republishedReady = connection is ModularPilotConnection.Ready &&
        this != null && this.identity == identity && this.sequence != sequence
    val needsAttempt = this == null &&
        (connection is ModularPilotConnection.Ready || connection is ModularPilotConnection.Failed)
    if (needsAttempt || republishedReady) {
        requestReopen()
        return PhoneLinkReopenRequest(identity, sequence)
    }
    return this ?: PhoneLinkReopenRequest(identity, sequence)
}

/**
 * One live phone-link gate reading together with the Bluetooth access it observed.
 *
 * The access keeps a refusal explainable: [BluetoothAccess.Ready] and [BluetoothAccess.Off] establish
 * whether the phone can have a link, while an access that cannot observe it (permission denied,
 * unsupported or an unknown radio) must not be reported as a confirmed loss.
 */
internal data class PhoneLinkGateReading(val freshness: PhoneLinkFreshness, val access: BluetoothAccess)

/**
 * Keeps a modular session blocked after the phone's Bluetooth link returns until
 * a fresh confirmed state replaces every state seen while the link was gone.
 *
 * Callers pass an opaque ready identity: the [PhoneLinkConfirmedIdentity] of a confirmed Ready
 * snapshot. A lost state during an in-progress reconnect stays gated; the caller requests one
 * reconnect for that stale interval.
 *
 * Republishing the same confirmed Ready under a new surface sequence keeps that identity, so the
 * gate keeps the block until a snapshot of another session or another confirmed revision arrives.
 * An owner whose queued reopen was dropped as stale therefore asks for it again with the
 * republished sequence instead of clearing the block without a fresh synchronization.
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
        observed: Boolean = true,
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
        if (!observed) {
            // The link cannot be observed right now: keep control blocked and do not ask for a
            // reconnect until a positive observation shows the link is back.
            return PhoneLinkFreshness(blocked = true, needsFreshSync = false)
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
 * One phone-link control gate per owner (`DeviceService`, `OpenSCQ30RootViewModel`,
 * `ModularPilotViewModel` and `ModularPilotSurfacePresenter`) for synchronised access to the one
 * shared fact: every owner feeds it the same monitor snapshot, the same confirmed snapshot identity
 * and the same Ready state, so a given snapshot yields the same answer everywhere.
 *
 * The phone's observed link decides [phoneLinkBlocksControl], and a lost link keeps
 * control blocked until a fresh ready identity is published after the link returns. An unobservable
 * scan keeps the block without requesting a fresh session; only a positive observation can reopen.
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
            observed = signals.access == BluetoothAccess.Ready,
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
