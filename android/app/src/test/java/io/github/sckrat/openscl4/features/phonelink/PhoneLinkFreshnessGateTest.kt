package io.github.sckrat.openscl4.features.phonelink

import android.bluetooth.BluetoothProfile
import io.github.sckrat.openscl4.features.modular.ModularSessionToken
import org.junit.Assert.assertEquals
import org.junit.Test

class PhoneLinkFreshnessGateTest {
    @Test
    fun aReadySnapshotSeenWhileTheLinkWasGoneNeedsANewSessionAfterItReturns() {
        val gate = PhoneLinkFreshnessGate()
        val former = ModularSessionToken(1L)
        val replacement = ModularSessionToken(2L)

        assertEquals(PhoneLinkFreshness(blocked = false, needsFreshSync = false), gate.update(false, former, true))
        assertEquals(PhoneLinkFreshness(blocked = true, needsFreshSync = false), gate.update(true, former, true))
        assertEquals(PhoneLinkFreshness(blocked = true, needsFreshSync = true), gate.update(false, former, true))
        assertEquals(PhoneLinkFreshness(blocked = true, needsFreshSync = true), gate.update(false, replacement, false))
        assertEquals(PhoneLinkFreshness(blocked = false, needsFreshSync = false), gate.update(false, replacement, true))
    }

    @Test
    fun aReconnectThatFinishesWhileStillBlockedDoesNotCountAsFreshAfterReturn() {
        val gate = PhoneLinkFreshnessGate()
        val former = ModularSessionToken(1L)
        val whileDisconnected = ModularSessionToken(2L)
        val afterReturn = ModularSessionToken(3L)
        gate.update(true, former, true)
        gate.update(true, null, false)
        gate.update(true, whileDisconnected, true)

        assertEquals(
            PhoneLinkFreshness(blocked = true, needsFreshSync = true),
            gate.update(false, whileDisconnected, true),
        )
        assertEquals(PhoneLinkFreshness(blocked = false, needsFreshSync = false), gate.update(false, afterReturn, true))
    }

    @Test
    fun anIntermediateStateWithoutATokenKeepsTheLastKnownSessionStaleAcrossLoss() {
        val gate = PhoneLinkFreshnessGate()
        val former = ModularSessionToken(1L)

        assertEquals(PhoneLinkFreshness(blocked = false, needsFreshSync = false), gate.update(false, former, true))
        assertEquals(PhoneLinkFreshness(blocked = true, needsFreshSync = false), gate.update(true, null, false))
        assertEquals(PhoneLinkFreshness(blocked = true, needsFreshSync = true), gate.update(false, null, false))
        assertEquals(PhoneLinkFreshness(blocked = true, needsFreshSync = true), gate.update(false, former, true))
        assertEquals(
            PhoneLinkFreshness(blocked = false, needsFreshSync = false),
            gate.update(false, ModularSessionToken(2L), true),
        )
    }

    @Test
    fun theFirstReadySessionAfterReturnRestoresControlWhenThereWasNoPreviousToken() {
        val gate = PhoneLinkFreshnessGate()

        assertEquals(PhoneLinkFreshness(blocked = true, needsFreshSync = false), gate.update(true, null, false))
        assertEquals(PhoneLinkFreshness(blocked = true, needsFreshSync = true), gate.update(false, null, false))
        assertEquals(PhoneLinkFreshness(blocked = true, needsFreshSync = true), gate.update(false, null, true))
        assertEquals(
            PhoneLinkFreshness(blocked = false, needsFreshSync = false),
            gate.update(false, ModularSessionToken(1L), true),
        )
    }

    @Test
    fun theSharedControlGateKeepsControlBlockedUntilAFreshReadyIsPublished() {
        val liberty = "F4:9D:8A:7C:99:06"
        val linked = PhoneLinkSignals(BluetoothAccess.Ready, setOf(liberty))
        val gate = PhoneLinkControlGate()
        val former = ModularSessionToken(1L)
        val replacement = ModularSessionToken(2L)

        assertEquals(
            PhoneLinkFreshness(blocked = false, needsFreshSync = false),
            gate.update(linked, liberty, liveSession = true, sessionToken = former, ready = true),
        )
        assertEquals(
            PhoneLinkFreshness(blocked = true, needsFreshSync = false),
            gate.update(
                PhoneLinkSignals(BluetoothAccess.Off),
                liberty,
                liveSession = true,
                sessionToken = former,
                ready = true,
            ),
        )
        assertEquals(
            PhoneLinkFreshness(blocked = true, needsFreshSync = true),
            gate.update(linked, liberty, liveSession = true, sessionToken = former, ready = true),
        )
        assertEquals(
            PhoneLinkFreshness(blocked = true, needsFreshSync = true),
            gate.update(linked, liberty, liveSession = false, sessionToken = replacement, ready = false),
        )
        assertEquals(
            PhoneLinkFreshness(blocked = false, needsFreshSync = false),
            gate.update(linked, liberty, liveSession = true, sessionToken = replacement, ready = true),
        )
    }

    @Test
    fun aNullScopeKeepsTheStaleMarkerOfTheSameAddress() {
        val gate = PhoneLinkFreshnessGate()
        val address = "synthetic-phone-target"
        val former = ModularSessionToken(1L)

        assertEquals(
            PhoneLinkFreshness(blocked = true, needsFreshSync = false),
            gate.update(true, former, true, address),
        )
        assertEquals(
            "a state without a controlled target is not gated",
            PhoneLinkFreshness(blocked = false, needsFreshSync = false),
            gate.update(false, null, false, scope = null),
        )
        assertEquals(
            "the old Ready session of the same address stays stale",
            PhoneLinkFreshness(blocked = true, needsFreshSync = true),
            gate.update(false, former, true, address),
        )
        assertEquals(
            "a new Ready session clears the stale marker",
            PhoneLinkFreshness(blocked = false, needsFreshSync = false),
            gate.update(false, ModularSessionToken(2L), true, address),
        )
    }

    @Test
    fun aTransientlyEmptySnapshotWithALiveSessionDoesNotBlockControl() {
        val liberty = "F4:9D:8A:7C:99:06"
        val gate = PhoneLinkControlGate()

        assertEquals(
            PhoneLinkFreshness(blocked = false, needsFreshSync = false),
            gate.update(
                PhoneLinkSignals(BluetoothAccess.Ready),
                liberty,
                liveSession = true,
                sessionToken = ModularSessionToken(1L),
                ready = true,
            ),
        )
    }

    @Test
    fun coalescedAudioLossAndReturnStillRequireANewSessionToken() {
        val address = "02:00:00:00:00:01"
        val previous = ModularSessionToken(1L)
        val replacement = ModularSessionToken(2L)
        val waitingGate = PhoneLinkControlGate()
        val caughtUpGate = PhoneLinkControlGate()
        val core = PhoneLinkMonitorCore()
        core.applyScan(BluetoothAccess.Ready, emptySet())
        core.onAudioProfileConnected(BluetoothProfile.A2DP, address)
        for (gate in listOf(waitingGate, caughtUpGate)) {
            assertEquals(
                PhoneLinkFreshness(blocked = false, needsFreshSync = false),
                gate.update(core.snapshot.value, address, liveSession = true, sessionToken = previous, ready = true),
            )
        }

        core.onAudioProfileDisconnected(BluetoothProfile.A2DP, address, previouslyConnected = true)
        core.onAudioProfileConnected(BluetoothProfile.A2DP, address)
        val returned = core.snapshot.value

        assertEquals(
            PhoneLinkFreshness(blocked = true, needsFreshSync = true),
            waitingGate.update(returned, address, liveSession = true, sessionToken = previous, ready = true),
        )
        assertEquals(
            PhoneLinkFreshness(blocked = false, needsFreshSync = false),
            waitingGate.update(returned, address, liveSession = true, sessionToken = replacement, ready = true),
        )
        assertEquals(
            PhoneLinkFreshness(blocked = false, needsFreshSync = false),
            caughtUpGate.update(returned, address, liveSession = true, sessionToken = replacement, ready = true),
        )
    }

    @Test
    fun aNewTargetBaselinesItsPastLossesAndStillBlocksAnOngoingLoss() {
        val first = "02:00:00:00:00:01"
        val second = "02:00:00:00:00:0A"
        val gate = PhoneLinkControlGate()
        val core = PhoneLinkMonitorCore()
        core.applyScan(BluetoothAccess.Ready, setOf(first))
        core.onAudioProfileDisconnected(BluetoothProfile.A2DP, second, previouslyConnected = true)
        core.onAudioProfileConnected(BluetoothProfile.A2DP, second)

        val former = ModularSessionToken(1L)
        val selected = ModularSessionToken(2L)
        gate.update(core.snapshot.value, first, liveSession = true, sessionToken = former, ready = true)
        assertEquals(
            PhoneLinkFreshness(blocked = false, needsFreshSync = false),
            gate.update(core.snapshot.value, second, liveSession = true, sessionToken = selected, ready = true),
        )

        core.onAudioProfileDisconnected(BluetoothProfile.A2DP, second, previouslyConnected = true)
        assertEquals(
            PhoneLinkFreshness(blocked = true, needsFreshSync = false),
            PhoneLinkControlGate().update(
                core.snapshot.value,
                second,
                liveSession = true,
                sessionToken = selected,
                ready = true,
            ),
        )
    }
}
