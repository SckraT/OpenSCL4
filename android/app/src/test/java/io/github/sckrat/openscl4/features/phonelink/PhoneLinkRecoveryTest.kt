package io.github.sckrat.openscl4.features.phonelink

import io.github.sckrat.openscl4.features.modular.ModularSessionToken
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The phone link is decided by the monitor's observations and explicit ACL events, never by the
 * last Ready revision a session still publishes after the physical link dropped.
 */
class PhoneLinkRecoveryTest {
    private val target = "AA:BB:CC:DD:EE:01"
    private val other = "AA:BB:CC:DD:EE:02"

    @Test
    fun readyThenAclDisconnectBlocksControlBeforeTheDelayedEof() {
        val core = linkedCore()
        val gate = PhoneLinkControlGate()

        assertEquals(
            PhoneLinkFreshness(blocked = false, needsFreshSync = false),
            gate.update(core.snapshot.value, target, liveSession = true, sessionToken = token(4), ready = true),
        )

        // The RFCOMM socket has not reported EOF yet and the old Ready revision is still published.
        core.onAclDisconnected(target)

        assertEquals(
            "an explicit ACL disconnect must block control at once",
            PhoneLinkFreshness(blocked = true, needsFreshSync = false),
            gate.update(core.snapshot.value, target, liveSession = true, sessionToken = token(4), ready = true),
        )
    }

    @Test
    fun readyThenAclDisconnectWithAnotherBluetoothDeviceBlocksControl() {
        val core = PhoneLinkMonitorCore()
        core.applyScan(BluetoothAccess.Ready, emptySet())
        core.onAclConnected(target)
        core.onAclConnected(other)
        val gate = PhoneLinkControlGate()
        assertFalse(
            gate.update(core.snapshot.value, target, liveSession = true, sessionToken = token(4), ready = true).blocked,
        )

        core.onAclDisconnected(target)

        assertTrue(
            "another observed device must not turn the disconnected target into Unknown",
            gate.update(core.snapshot.value, target, liveSession = true, sessionToken = token(4), ready = true).blocked,
        )
    }

    @Test
    fun readyThenAclDisconnectOfTheOnlyObservedDeviceBlocksControl() {
        val core = PhoneLinkMonitorCore()
        core.applyScan(BluetoothAccess.Ready, emptySet())
        core.onAclConnected(target)
        val gate = PhoneLinkControlGate()
        assertFalse(
            gate.update(core.snapshot.value, target, liveSession = true, sessionToken = token(4), ready = true).blocked,
        )

        core.onAclDisconnected(target)

        assertTrue(
            "an empty observation after an explicit disconnect is a confirmed loss, not an unknown",
            gate.update(core.snapshot.value, target, liveSession = true, sessionToken = token(4), ready = true).blocked,
        )
    }

    @Test
    fun aTemporaryAbsenceOfObservationsWithoutAnExplicitDisconnectDoesNotBlock() {
        val core = PhoneLinkMonitorCore()
        core.applyScan(BluetoothAccess.Ready, emptySet())
        val gate = PhoneLinkControlGate()

        assertEquals(
            "an empty snapshot without an explicit disconnect is not evidence of a physical loss",
            PhoneLinkFreshness(blocked = false, needsFreshSync = false),
            gate.update(core.snapshot.value, target, liveSession = true, sessionToken = token(1), ready = true),
        )
    }

    @Test
    fun bluetoothOffAndOnKeepsControlBlockedUntilANewReadySession() {
        val core = linkedCore()
        val gate = PhoneLinkControlGate()
        assertEquals(
            PhoneLinkFreshness(blocked = false, needsFreshSync = false),
            gate.update(core.snapshot.value, target, liveSession = true, sessionToken = token(4), ready = true),
        )

        core.onAdapterOff()
        assertEquals(
            PhoneLinkFreshness(blocked = true, needsFreshSync = false),
            gate.update(core.snapshot.value, target, liveSession = true, sessionToken = token(4), ready = true),
        )

        core.onAdapterOn()
        assertEquals(
            "the adapter returned but the link cannot be observed yet: keep the block without a reopen",
            PhoneLinkFreshness(blocked = true, needsFreshSync = false),
            gate.update(core.snapshot.value, target, liveSession = true, sessionToken = token(4), ready = true),
        )

        core.applyScan(BluetoothAccess.Ready, setOf(target))
        core.onAclConnected(target)
        assertEquals(
            PhoneLinkFreshness(blocked = true, needsFreshSync = true),
            gate.update(core.snapshot.value, target, liveSession = true, sessionToken = token(4), ready = true),
        )
        assertEquals(
            "a new Ready session restores control",
            PhoneLinkFreshness(blocked = false, needsFreshSync = false),
            gate.update(core.snapshot.value, target, liveSession = true, sessionToken = token(5), ready = true),
        )
    }

    @Test
    fun permissionLossBlocksAndRecoveryNeedsANewReadySession() {
        val core = linkedCore()
        val gate = PhoneLinkControlGate()
        assertEquals(
            PhoneLinkFreshness(blocked = false, needsFreshSync = false),
            gate.update(core.snapshot.value, target, liveSession = true, sessionToken = token(4), ready = true),
        )

        core.applyScan(BluetoothAccess.PermissionDenied, emptySet())
        assertEquals(
            PhoneLinkFreshness(blocked = true, needsFreshSync = false),
            gate.update(core.snapshot.value, target, liveSession = true, sessionToken = token(4), ready = true),
        )

        core.applyScan(BluetoothAccess.Ready, setOf(target))
        assertEquals(
            "the former Ready is stale after the permission returns",
            PhoneLinkFreshness(blocked = true, needsFreshSync = true),
            gate.update(core.snapshot.value, target, liveSession = true, sessionToken = token(4), ready = true),
        )
        assertEquals(
            PhoneLinkFreshness(blocked = false, needsFreshSync = false),
            gate.update(core.snapshot.value, target, liveSession = true, sessionToken = token(5), ready = true),
        )
    }

    @Test
    fun theFormerReadyAfterAnAclBreakDoesNotClearTheControlBlock() {
        val core = linkedCore()
        val gate = PhoneLinkControlGate()
        assertEquals(
            PhoneLinkFreshness(blocked = false, needsFreshSync = false),
            gate.update(core.snapshot.value, target, liveSession = true, sessionToken = token(4), ready = true),
        )
        core.onAclDisconnected(target)
        assertEquals(
            PhoneLinkFreshness(blocked = true, needsFreshSync = false),
            gate.update(core.snapshot.value, target, liveSession = true, sessionToken = token(4), ready = true),
        )

        // The phone link returns and a fresh scan observes it, but only the former Ready is published.
        core.applyScan(BluetoothAccess.Ready, setOf(target))
        assertEquals(
            "the former Ready session needs a fresh synchronization",
            PhoneLinkFreshness(blocked = true, needsFreshSync = true),
            gate.update(core.snapshot.value, target, liveSession = true, sessionToken = token(4), ready = true),
        )
    }

    @Test
    fun aFreshReadyAfterAnAclRecoveryRestoresControl() {
        val core = linkedCore()
        val gate = PhoneLinkControlGate()
        core.onAclDisconnected(target)
        assertEquals(
            PhoneLinkFreshness(blocked = true, needsFreshSync = false),
            gate.update(core.snapshot.value, target, liveSession = true, sessionToken = token(4), ready = true),
        )
        core.applyScan(BluetoothAccess.Ready, setOf(target))
        assertEquals(
            PhoneLinkFreshness(blocked = true, needsFreshSync = true),
            gate.update(core.snapshot.value, target, liveSession = true, sessionToken = token(4), ready = true),
        )

        assertEquals(
            PhoneLinkFreshness(blocked = false, needsFreshSync = false),
            gate.update(core.snapshot.value, target, liveSession = true, sessionToken = token(5), ready = true),
        )
    }

    @Test
    fun aLateDisconnectEventOfAnotherDeviceDoesNotBlockTheSelectedDevice() {
        val core = PhoneLinkMonitorCore()
        core.applyScan(BluetoothAccess.Ready, emptySet())
        core.onAclConnected(target)
        core.onAclConnected(other)
        val gate = PhoneLinkControlGate()
        assertEquals(
            PhoneLinkFreshness(blocked = false, needsFreshSync = false),
            gate.update(core.snapshot.value, target, liveSession = true, sessionToken = token(4), ready = true),
        )

        // The selected device is target; a late event of the previous device arrives afterwards.
        core.onAclDisconnected(other)

        assertEquals(
            PhoneLinkFreshness(blocked = false, needsFreshSync = false),
            gate.update(core.snapshot.value, target, liveSession = true, sessionToken = token(4), ready = true),
        )
        assertTrue(
            "the late event still blocks the device it belongs to",
            gate.update(core.snapshot.value, other, liveSession = false, sessionToken = token(4), ready = true).blocked,
        )

        // A late reconnect of the previous device does not change the selected device's fresh observation.
        core.onAclConnected(other)
        assertEquals(
            PhoneLinkFreshness(blocked = false, needsFreshSync = false),
            gate.update(core.snapshot.value, target, liveSession = true, sessionToken = token(4), ready = true),
        )
    }

    @Test
    fun switchingToAnotherDeviceDuringARecoveryDoesNotInheritTheStaleBlock() {
        val core = linkedCore()
        val gate = PhoneLinkControlGate()
        assertEquals(
            PhoneLinkFreshness(blocked = false, needsFreshSync = false),
            gate.update(core.snapshot.value, target, liveSession = true, sessionToken = token(4), ready = true),
        )
        core.onAclDisconnected(target)
        assertEquals(
            PhoneLinkFreshness(blocked = true, needsFreshSync = false),
            gate.update(core.snapshot.value, target, liveSession = true, sessionToken = token(4), ready = true),
        )

        // The user selects another device while the first one is still gone; the new target is linked.
        val next = PhoneLinkMonitorCore()
        next.applyScan(BluetoothAccess.Ready, setOf(other))
        next.onAclConnected(other)
        assertEquals(
            "the previous device's loss does not force a recovery of the new target",
            PhoneLinkFreshness(blocked = false, needsFreshSync = false),
            gate.update(next.snapshot.value, other, liveSession = false, sessionToken = token(5), ready = false),
        )
        assertEquals(
            PhoneLinkFreshness(blocked = false, needsFreshSync = false),
            gate.update(next.snapshot.value, other, liveSession = true, sessionToken = token(6), ready = true),
        )
    }

    @Test
    fun repeatedAclDisconnectEventsKeepOneBlockedStateAndOneRecoveryNeed() {
        val core = linkedCore()
        val gate = PhoneLinkControlGate()
        assertEquals(
            PhoneLinkFreshness(blocked = false, needsFreshSync = false),
            gate.update(core.snapshot.value, target, liveSession = true, sessionToken = token(4), ready = true),
        )

        core.onAclDisconnected(target)
        val first = gate.update(core.snapshot.value, target, liveSession = true, sessionToken = token(4), ready = true)
        repeat(4) { core.onAclDisconnected(target) }
        val repeated = gate.update(
            core.snapshot.value,
            target,
            liveSession = true,
            sessionToken = token(4),
            ready = true,
        )

        assertEquals(PhoneLinkFreshness(blocked = true, needsFreshSync = false), first)
        assertEquals("repeated break events keep the same blocked state", first, repeated)

        core.onAclConnected(target)
        assertEquals(
            PhoneLinkFreshness(blocked = true, needsFreshSync = true),
            gate.update(core.snapshot.value, target, liveSession = true, sessionToken = token(4), ready = true),
        )
        core.onProfileDevices(profile = 1, addresses = setOf(target))
        assertEquals(
            "later observations of the returned link keep the same one fresh-sync need",
            PhoneLinkFreshness(blocked = true, needsFreshSync = true),
            gate.update(core.snapshot.value, target, liveSession = true, sessionToken = token(4), ready = true),
        )
    }

    private fun token(generation: Long) = ModularSessionToken(generation)

    private fun linkedCore(): PhoneLinkMonitorCore = PhoneLinkMonitorCore().also { core ->
        core.applyScan(BluetoothAccess.Ready, setOf(target))
        core.onAclConnected(target)
    }
}
