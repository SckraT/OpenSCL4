package com.oppzippy.openscq30.features.phonelink

import org.junit.Assert.assertEquals
import org.junit.Test

class PhoneLinkFreshnessGateTest {
    @Test
    fun aReadySnapshotSeenWhileTheLinkWasGoneNeedsANewSequenceAfterItReturns() {
        val gate = PhoneLinkFreshnessGate()

        assertEquals(PhoneLinkFreshness(blocked = false, needsFreshSync = false), gate.update(false, 4, true))
        assertEquals(PhoneLinkFreshness(blocked = true, needsFreshSync = false), gate.update(true, 4, true))
        assertEquals(PhoneLinkFreshness(blocked = true, needsFreshSync = true), gate.update(false, 4, true))
        assertEquals(PhoneLinkFreshness(blocked = true, needsFreshSync = true), gate.update(false, 5, false))
        assertEquals(PhoneLinkFreshness(blocked = false, needsFreshSync = false), gate.update(false, 6, true))
        assertEquals(PhoneLinkFreshness(blocked = false, needsFreshSync = false), gate.update(false, 7, true))
    }

    @Test
    fun aReconnectThatFinishesWhileStillBlockedDoesNotCountAsFreshAfterReturn() {
        val gate = PhoneLinkFreshnessGate()
        gate.update(true, 10, true)
        gate.update(true, 11, false)
        gate.update(true, 12, true)

        assertEquals(PhoneLinkFreshness(blocked = true, needsFreshSync = true), gate.update(false, 12, true))
        assertEquals(PhoneLinkFreshness(blocked = false, needsFreshSync = false), gate.update(false, 13, true))
    }

    @Test
    fun theSharedControlGateKeepsControlBlockedUntilAFreshReadyIsPublished() {
        val liberty = "F4:9D:8A:7C:99:06"
        val linked = PhoneLinkSignals(BluetoothAccess.Ready, setOf(liberty))
        val gate = PhoneLinkControlGate()

        assertEquals(
            PhoneLinkFreshness(blocked = false, needsFreshSync = false),
            gate.update(linked, liberty, liveSession = true, identity = 4L, ready = true),
        )
        assertEquals(
            PhoneLinkFreshness(blocked = true, needsFreshSync = false),
            gate.update(
                PhoneLinkSignals(BluetoothAccess.Off),
                liberty,
                liveSession = true,
                identity = 4L,
                ready = true,
            ),
        )
        assertEquals(
            PhoneLinkFreshness(blocked = true, needsFreshSync = true),
            gate.update(linked, liberty, liveSession = true, identity = 4L, ready = true),
        )
        assertEquals(
            PhoneLinkFreshness(blocked = true, needsFreshSync = true),
            gate.update(linked, liberty, liveSession = true, identity = 5L, ready = false),
        )
        assertEquals(
            PhoneLinkFreshness(blocked = false, needsFreshSync = false),
            gate.update(linked, liberty, liveSession = true, identity = 6L, ready = true),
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
                identity = 1L,
                ready = true,
            ),
        )
    }
}
