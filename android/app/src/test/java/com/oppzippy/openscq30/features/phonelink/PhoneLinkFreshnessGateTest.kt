package com.oppzippy.openscq30.features.phonelink

import com.oppzippy.openscq30.features.modular.ModularSessionToken
import org.junit.Assert.assertEquals
import org.junit.Test

class PhoneLinkFreshnessGateTest {
    @Test
    fun aReadySnapshotSeenWhileTheLinkWasGoneNeedsANewIdentityAfterItReturns() {
        val gate = PhoneLinkFreshnessGate()

        assertEquals(PhoneLinkFreshness(blocked = false, needsFreshSync = false), gate.update(false, ready(4), true))
        assertEquals(PhoneLinkFreshness(blocked = true, needsFreshSync = false), gate.update(true, ready(4), true))
        assertEquals(PhoneLinkFreshness(blocked = true, needsFreshSync = true), gate.update(false, ready(4), true))
        assertEquals(PhoneLinkFreshness(blocked = true, needsFreshSync = true), gate.update(false, ready(5), false))
        assertEquals(PhoneLinkFreshness(blocked = false, needsFreshSync = false), gate.update(false, ready(6), true))
        assertEquals(PhoneLinkFreshness(blocked = false, needsFreshSync = false), gate.update(false, ready(7), true))
    }

    @Test
    fun aReconnectThatFinishesWhileStillBlockedDoesNotCountAsFreshAfterReturn() {
        val gate = PhoneLinkFreshnessGate()
        gate.update(true, ready(10), true)
        gate.update(true, ready(11), false)
        gate.update(true, ready(12), true)

        assertEquals(PhoneLinkFreshness(blocked = true, needsFreshSync = true), gate.update(false, ready(12), true))
        assertEquals(PhoneLinkFreshness(blocked = false, needsFreshSync = false), gate.update(false, ready(13), true))
    }

    @Test
    fun aRepublishedConfirmedSnapshotKeepsTheBlockUntilItsIdentityChanges() {
        val gate = PhoneLinkFreshnessGate()
        val session = ModularSessionToken(1L)
        val confirmed = PhoneLinkConfirmedIdentity(session, revision = 4L)

        assertEquals(PhoneLinkFreshness(blocked = false, needsFreshSync = false), gate.update(false, confirmed, true))
        assertEquals(PhoneLinkFreshness(blocked = true, needsFreshSync = false), gate.update(true, confirmed, true))
        assertEquals(
            "a republished snapshot carries the same confirmed identity",
            PhoneLinkFreshness(blocked = true, needsFreshSync = true),
            gate.update(false, PhoneLinkConfirmedIdentity(session, revision = 4L), true),
        )
        val renewed = PhoneLinkConfirmedIdentity(session, revision = 5L)
        assertEquals(
            "a newer confirmed revision is another identity",
            PhoneLinkFreshness(blocked = false, needsFreshSync = false),
            gate.update(false, renewed, true),
        )
        assertEquals(PhoneLinkFreshness(blocked = true, needsFreshSync = false), gate.update(true, renewed, true))
        assertEquals(
            "a snapshot of another session is another identity",
            PhoneLinkFreshness(blocked = false, needsFreshSync = false),
            gate.update(false, PhoneLinkConfirmedIdentity(ModularSessionToken(2L), revision = 5L), true),
        )
    }

    @Test
    fun theSharedControlGateKeepsControlBlockedUntilAFreshReadyIsPublished() {
        val liberty = "F4:9D:8A:7C:99:06"
        val linked = PhoneLinkSignals(BluetoothAccess.Ready, setOf(liberty))
        val gate = PhoneLinkControlGate()

        assertEquals(
            PhoneLinkFreshness(blocked = false, needsFreshSync = false),
            gate.update(linked, liberty, liveSession = true, identity = ready(4), ready = true),
        )
        assertEquals(
            PhoneLinkFreshness(blocked = true, needsFreshSync = false),
            gate.update(
                PhoneLinkSignals(BluetoothAccess.Off),
                liberty,
                liveSession = true,
                identity = ready(4),
                ready = true,
            ),
        )
        assertEquals(
            PhoneLinkFreshness(blocked = true, needsFreshSync = true),
            gate.update(linked, liberty, liveSession = true, identity = ready(4), ready = true),
        )
        assertEquals(
            PhoneLinkFreshness(blocked = true, needsFreshSync = true),
            gate.update(linked, liberty, liveSession = true, identity = ready(5), ready = false),
        )
        assertEquals(
            PhoneLinkFreshness(blocked = false, needsFreshSync = false),
            gate.update(linked, liberty, liveSession = true, identity = ready(6), ready = true),
        )
    }

    @Test
    fun aNullScopeKeepsTheStaleMarkerOfTheSameAddress() {
        val gate = PhoneLinkFreshnessGate()
        val address = "synthetic-phone-target"

        assertEquals(
            PhoneLinkFreshness(blocked = true, needsFreshSync = false),
            gate.update(true, ready(4), true, address),
        )
        assertEquals(
            "a state without a controlled target is not gated",
            PhoneLinkFreshness(blocked = false, needsFreshSync = false),
            gate.update(false, ready(4), true, scope = null),
        )
        assertEquals(
            "the same address returns with the old Ready revision still stale",
            PhoneLinkFreshness(blocked = true, needsFreshSync = true),
            gate.update(false, ready(4), true, address),
        )
        assertEquals(
            "only a fresh identity clears the stale marker",
            PhoneLinkFreshness(blocked = false, needsFreshSync = false),
            gate.update(false, ready(5), true, address),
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
                identity = ready(1),
                ready = true,
            ),
        )
    }

    private fun ready(revision: Long, token: Long = 1L) =
        PhoneLinkConfirmedIdentity(ModularSessionToken(token), revision)
}
