package com.oppzippy.openscq30.features.phonelink

import com.oppzippy.openscq30.features.modular.ModularPilotConnection
import com.oppzippy.openscq30.features.modular.ModularSessionToken

/** The phone-link gate result for one published modular state. */
internal data class PhoneLinkFreshness(val blocked: Boolean, val needsFreshSync: Boolean)

/**
 * The surface sequence of a reopen request or the state that was already recovering on return.
 *
 * A queued request can be rejected when a newer sequence arrives. For a Ready state still blocked
 * by the gate, request a reopen for the new sequence even when the view also has a new revision.
 * An in-progress recovery owns its remaining window and can expose its terminal failure and Retry.
 */
internal data class PhoneLinkReopenRequest(val sequence: Long)

internal fun PhoneLinkReopenRequest?.onPhoneLinkReturn(
    connection: ModularPilotConnection,
    sequence: Long,
    requestReopen: () -> Unit,
): PhoneLinkReopenRequest {
    val staleReady = connection is ModularPilotConnection.Ready && this?.sequence != sequence
    val failedBeforeReturn = connection is ModularPilotConnection.Failed && this == null
    if (staleReady || failedBeforeReturn) {
        requestReopen()
        return PhoneLinkReopenRequest(sequence)
    }
    return this ?: PhoneLinkReopenRequest(sequence)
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
 * Keeps control blocked after a loss until a newly synchronized session is Ready. A revision can
 * publish updated local data from the same session cache. The gate uses the service session token,
 * preserving the last known token across intermediate states that carry no token.
 */
internal class PhoneLinkFreshnessGate {
    private var lastSessionToken: ModularSessionToken? = null
    private var targetScope: String? = null
    private var lastAudioLossEpoch: Long? = null
    private var awaitingFreshSession = false

    @Synchronized
    fun update(
        physicallyBlocked: Boolean,
        sessionToken: ModularSessionToken?,
        ready: Boolean,
        scope: String? = null,
        observed: Boolean = true,
        audioLossEpoch: Long = 0L,
    ): PhoneLinkFreshness {
        if (scope != targetScope) {
            if (scope == null) {
                // A temporary absence of a controlled target preserves that target's recovery state.
                return PhoneLinkFreshness(blocked = false, needsFreshSync = false)
            }
            reset()
            targetScope = scope
        }
        // The first reading establishes a baseline for this target. Later epochs can expose a loss
        // even when the monitor has already confirmed the return.
        val audioWasLost = lastAudioLossEpoch?.let { audioLossEpoch > it } == true
        lastAudioLossEpoch = maxOf(lastAudioLossEpoch ?: 0L, audioLossEpoch)
        if (physicallyBlocked || audioWasLost) {
            awaitingFreshSession = true
        }
        if (!awaitingFreshSession || physicallyBlocked || !observed) {
            // Until Bluetooth is observable again, track the latest session without requesting a reopen.
            lastSessionToken = sessionToken ?: lastSessionToken
            return PhoneLinkFreshness(blocked = awaitingFreshSession, needsFreshSync = false)
        }
        if (ready && sessionToken != null && sessionToken != lastSessionToken) {
            lastSessionToken = sessionToken
            awaitingFreshSession = false
        }
        return PhoneLinkFreshness(blocked = awaitingFreshSession, needsFreshSync = awaitingFreshSession)
    }

    @Synchronized
    fun reset() {
        lastSessionToken = null
        targetScope = null
        lastAudioLossEpoch = null
        awaitingFreshSession = false
    }
}

/**
 * One phone-link control gate per owner (`DeviceService`, `OpenSCQ30RootViewModel`,
 * `ModularPilotViewModel` and `ModularPilotSurfacePresenter`) for synchronised access to the one
 * shared fact: every owner feeds it the same monitor snapshot, the same session token
 * and the same Ready state, so a given snapshot yields the same answer everywhere.
 *
 * The phone's observed link decides [phoneLinkBlocksControl], and a lost link keeps
 * control blocked until a new session is Ready after the link returns. An unobservable
 * scan keeps the block without requesting a fresh session; only a positive observation can reopen.
 */
internal class PhoneLinkControlGate {
    private val freshness = PhoneLinkFreshnessGate()

    @Synchronized
    fun update(
        signals: PhoneLinkSignals,
        address: String?,
        liveSession: Boolean,
        sessionToken: ModularSessionToken?,
        ready: Boolean,
    ): PhoneLinkFreshness {
        val physicallyBlocked = phoneLinkBlocksControl(signals, address, liveSession)
        val scope = address?.let(::canonicalMacAddress)
        val freshness = freshness.update(
            physicallyBlocked = physicallyBlocked,
            sessionToken = sessionToken,
            ready = ready,
            scope = scope,
            observed = signals.access == BluetoothAccess.Ready,
            audioLossEpoch = scope?.let(signals.audioLossEpochs::get) ?: 0L,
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
