package io.github.sckrat.openscl4.features.autoconnect

import io.github.sckrat.openscl4.features.modular.DISCONNECTED_FAILURE
import io.github.sckrat.openscl4.features.modular.DemoSessionUiState
import io.github.sckrat.openscl4.features.modular.FakeModularSessions
import io.github.sckrat.openscl4.features.modular.ModularDeviceService
import io.github.sckrat.openscl4.features.modular.ModularSessionNotOpenException
import io.github.sckrat.openscl4.features.modular.failedView
import io.github.sckrat.openscl4.features.modular.snapshot
import io.github.sckrat.openscl4.features.modular.toSessionView
import io.github.sckrat.openscl4.features.phonelink.BluetoothAccess
import io.github.sckrat.openscl4.features.phonelink.FakePhoneLinkMonitor
import io.github.sckrat.openscl4.features.phonelink.PhoneLinkSignals
import io.github.sckrat.openscl4.features.phonelink.canonicalMacAddress
import io.github.sckrat.openscl4.features.soundcoredevice.ModularTargetResolver
import io.github.sckrat.openscl4.features.soundcoredevice.RfcommServiceDiscovery
import io.github.sckrat.openscl4.features.soundcoredevice.RfcommServiceDiscoverySource
import io.github.sckrat.openscl4.lib.bindings.AndroidRfcommConnector
import io.github.sckrat.openscl4.lib.bindings.AndroidRfcommLink
import io.github.sckrat.openscl4.lib.bindings.ModularConnection
import io.github.sckrat.openscl4.lib.bindings.ModularIoStage
import io.github.sckrat.openscl4.lib.bindings.ModularRfcommService
import io.github.sckrat.openscl4.lib.bindings.ModularRfcommTarget
import io.github.sckrat.openscl4.lib.bindings.ModularSessionFailure
import io.github.sckrat.openscl4.lib.bindings.ModularSnapshot
import io.github.sckrat.openscl4.lib.bindings.ModularSoundMode
import io.github.sckrat.openscl4.lib.bindings.ModularTransportFailure
import io.github.sckrat.openscl4.lib.wrapper.PairedDevice
import java.util.UUID
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The coordinator as the single owner of a selected saved device (closed mode).
 *
 * The resolver is the real [ModularTargetResolver] over a scripted saved-device list and a scripted
 * `BluetoothDevice.uuids` answer; the modular service is the real service over the fake bridge of the
 * modular service tests, so these tests count every open, subscribe and close the service performs.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class AutoConnectCoordinatorTargetTest {
    @Test
    fun theInitialClosedReplayDoesNotInvalidateTheFirstDemoRequest() = runTest {
        val fixture = fixture(emptyList())
        val displayed = fixture.coordinator.sessionState.value
        assertTrue("the first widget action needs a published sequence", displayed.sequence > 0L)
        // The service replays Closed between the screen reading the revision and the queue handling its request.
        runCurrent()
        assertEquals(displayed.sequence, fixture.coordinator.sessionState.value.sequence)
        fixture.coordinator.requestDemoSessionOpen(displayed.sequence)
        runCurrent()

        assertEquals(1, fixture.bridges.created.size)
        val bridge = fixture.bridges.last()
        assertEquals(1, bridge.openDemoCount)
        assertEquals(1, bridge.subscribeCount)
        bridge.emitReady()
        runCurrent()
        assertTrue(ready(fixture.coordinator, fixture.service))

        // The same request really is stale once the session changes.
        fixture.coordinator.requestDemoSessionOpen(displayed.sequence)
        runCurrent()
        assertEquals(1, fixture.bridges.created.size)
        assertEquals(1, bridge.subscribeCount)
        assertTrue(ready(fixture.coordinator, fixture.service))
    }

    @Test
    fun aSavedDeviceOpensItsRealTargetAndNeverTheDemo() = runTest {
        val connector = FakeConnector()
        val fixture = fixture(listOf(realA3954()), connector = connector)

        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()

        assertEquals(1, fixture.bridges.created.size)
        val bridge = fixture.bridges.last()
        assertEquals(0, bridge.openDemoCount)
        assertEquals(1, bridge.openRealCount)
        assertEquals(ADDRESS.lowercase(), bridge.openRealTargets.single().macAddress)
        assertEquals(SERVICE_UUID, bridge.openRealTargets.single().serviceUuid)
        assertSame(connector, bridge.openRealConnectors.single())
        assertTrue(fixture.service.isOpen)
        assertFalse("a session that has not synchronized yet admits no write", writable(fixture.coordinator))

        bridge.emitReady()
        runCurrent()
        assertTrue(ready(fixture.coordinator, fixture.service))
        assertTrue(writable(fixture.coordinator))
    }

    @Test
    fun aRealOpenFailureNeverStartsTheDemoOrASecondBackend() = runTest {
        val fixture = fixture(listOf(realA3954()))
        fixture.bridges.failNextOpen(IllegalStateException("the selected socket could not be opened"))

        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()
        assertEquals(1, fixture.bridges.created.size)
        assertEquals(1, fixture.bridges.last().openRealCount)

        advanceTimeBy(WINDOW)
        runCurrent()

        assertTrue(fixture.coordinator.sessionView.value.connection is ModularConnection.Failed)
        assertTrue("every attempt opened the selected real target", fixture.bridges.created.isNotEmpty())
        assertTrue(
            "no attempt of a failing real target falls back to the virtual demo",
            fixture.bridges.created.all { it.openDemoCount == 0 },
        )
        assertTrue(
            "every attempt of a failing real target opens a real target",
            fixture.bridges.created.all { it.openRealCount == 1 },
        )
        assertTrue(
            "the attempts all name the selected device",
            fixture.bridges.created.all { it.openRealTargets.single().macAddress == ADDRESS.lowercase() },
        )
    }

    @Test
    fun aRealAccessDeniedEndsInTheTypedCauseWithoutAnyDemoAttempt() = runTest {
        val fixture = fixture(listOf(realA3954()))
        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()
        val bridge = fixture.bridges.last()
        bridge.emit(failedView(bridge.current.revision + 1uL, ACCESS_DENIED, lastConfirmed = null))
        runCurrent()

        val failed = fixture.coordinator.sessionView.value.connection as ModularConnection.Failed
        assertEquals(ACCESS_DENIED, failed.failure)
        assertEquals(1, fixture.bridges.created.size)
        assertEquals(0, bridge.openDemoCount)

        advanceTimeBy(WINDOW * 2)
        runCurrent()
        assertEquals("a denied permission is terminal", 1, fixture.bridges.created.size)
    }

    @Test
    fun switchingToTheSecondDeviceOfOneModelReleasesTheFirstSessionFirst() = runTest {
        val devices = listOf(realA3954(), realA3954(OTHER_ADDRESS))
        val fixture = fixture(devices)

        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()
        fixture.bridges.last().emitReady()
        runCurrent()
        assertTrue(writable(fixture.coordinator))
        val firstTargetKey = fixture.coordinator.sessionState.value.targetKey
        val first = fixture.bridges.last()

        fixture.coordinator.requestSavedDeviceOpen(OTHER_ADDRESS)
        runCurrent()

        assertEquals(2, fixture.bridges.created.size)
        assertEquals(1, first.closeCount)
        assertEquals(0, first.activeRegistrations)
        assertEquals(1, first.registrationUnsubscribes)
        assertTrue(first.destroyed)
        val second = fixture.bridges.last()
        assertEquals(1, second.openRealCount)
        assertEquals(0, second.openDemoCount)
        assertEquals(OTHER_ADDRESS.lowercase(), second.openRealTargets.single().macAddress)
        val secondTargetKey = fixture.coordinator.sessionState.value.targetKey
        assertTrue("the new campaign publishes a new target key", secondTargetKey > firstTargetKey)
        assertEquals(null, fixture.coordinator.sessionState.value.sessionToken)
        assertEquals(
            listOf("openReal", "subscribe", "close", "destroy", "openReal", "subscribe"),
            fixture.bridges.events,
        )
        assertTrue(fixture.service.isOpen)

        second.emitReady()
        runCurrent()
        assertTrue(writable(fixture.coordinator))

        // A revision that arrives after the replaced session was closed belongs to the old device.
        val staleListener = requireNotNull(first.listener)
        staleListener.onView(
            failedView(
                revision = first.current.revision + 10uL,
                failure = DISCONNECTED_FAILURE,
                lastConfirmed = snapshot(),
            ),
        )
        runCurrent()
        assertTrue("a late revision of the replaced device is ignored", writable(fixture.coordinator))
        assertEquals(2, fixture.bridges.created.size)
        assertEquals(OTHER_ADDRESS.lowercase(), second.openRealTargets.single().macAddress)
    }

    @Test
    fun switchingDevicesDropsTheConfirmedSnapshotOfThePreviousOne() = runTest {
        val devices = listOf(realA3954(), realA3954(OTHER_ADDRESS))
        val fixture = fixture(devices)
        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()
        fixture.bridges.last().emitReady()
        runCurrent()
        assertTrue(writable(fixture.coordinator))

        fixture.coordinator.requestSavedDeviceOpen(OTHER_ADDRESS)
        runCurrent()
        assertTrue(fixture.coordinator.sessionView.value.connection is ModularConnection.Connecting)

        // The new device fails before it confirmed anything: the old snapshot must not come back.
        val second = fixture.bridges.last()
        second.emit(failedView(second.current.revision + 1uL, DISCONNECTED_FAILURE, lastConfirmed = null))
        runCurrent()
        assertTrue(
            "a failed new device must not resurrect the previous device's confirmed snapshot",
            fixture.coordinator.sessionView.value.connection is ModularConnection.Connecting,
        )

        advanceTimeBy(WINDOW)
        runCurrent()
        val failed = fixture.coordinator.sessionView.value.connection as ModularConnection.Failed
        assertEquals(DISCONNECTED_FAILURE, failed.failure)
        assertEquals(null, failed.lastConfirmed)
    }

    @Test
    fun aPresenceEventAndAManualSelectionOfTheSameDeviceShareOneAttempt() = runTest {
        val fixture = fixture(listOf(realA3954()))

        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        fixture.coordinator.requestSavedDeviceOpen(ADDRESS, fromSystemEvent = true)
        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()
        assertEquals(1, fixture.bridges.created.size)
        assertEquals(1, fixture.bridges.last().openRealCount)

        fixture.bridges.last().emitReady()
        runCurrent()
        assertTrue(writable(fixture.coordinator))

        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        fixture.coordinator.requestSavedDeviceOpen(ADDRESS, fromSystemEvent = true)
        runCurrent()
        assertEquals("coinciding requests of an active device open nothing", 1, fixture.bridges.created.size)
        assertTrue(writable(fixture.coordinator))
    }

    @Test
    fun aPresenceEventOpensTheSavedDeviceWithoutAManualOpen() = runTest {
        val fixture = fixture(listOf(realA3954()))

        fixture.coordinator.requestSavedDeviceOpen(ADDRESS, fromSystemEvent = true)
        runCurrent()

        assertEquals(1, fixture.bridges.created.size)
        assertEquals(1, fixture.bridges.last().openRealCount)
        assertEquals(0, fixture.bridges.last().openDemoCount)
        assertEquals(ADDRESS.lowercase(), fixture.bridges.last().openRealTargets.single().macAddress)
    }

    @Test
    fun aPhoneLinkReturnForcesAFreshModularSession() = runTest {
        val fixture = fixture(listOf(realA3954()))
        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()
        fixture.bridges.last().emitReady()
        runCurrent()
        assertTrue(writable(fixture.coordinator))

        fixture.coordinator.requestSessionReopen(expectedRevision = fixture.coordinator.sessionState.value.sequence)
        runCurrent()

        assertEquals("the previous socket is released before a fresh session opens", 2, fixture.bridges.created.size)
        assertEquals(
            ADDRESS.lowercase(),
            fixture.bridges.last().openRealTargets.single().macAddress,
        )
        assertFalse("the pre-loss Ready snapshot does not return", writable(fixture.coordinator))

        fixture.bridges.last().emitReady()
        runCurrent()
        assertTrue("only the freshly confirmed snapshot is writable again", writable(fixture.coordinator))
    }

    @Test
    fun anExplicitRetryDuringAutomaticRecoveryReplacesTheAttemptWithAFreshSession() = runTest {
        val fixture = fixture(listOf(realA3954()))
        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()
        fixture.bridges.last().emitReady()
        runCurrent()
        assertTrue(writable(fixture.coordinator))

        fixture.bridges.emitFailure()
        runCurrent()
        assertTrue(fixture.coordinator.sessionView.value.connection is ModularConnection.Reconnecting)
        assertEquals("the automatic recovery attempt started", 2, fixture.bridges.created.size)
        val automaticAttempt = fixture.bridges.last()

        fixture.coordinator.requestSessionReopen(expectedRevision = fixture.coordinator.sessionState.value.sequence)
        runCurrent()

        assertTrue("the superseded automatic attempt is released", automaticAttempt.closeCount > 0)
        assertEquals("the retry opens one fresh session", 3, fixture.bridges.created.size)
        assertEquals(ADDRESS.lowercase(), fixture.bridges.last().openRealTargets.single().macAddress)
        assertFalse("a retry is not writable before the fresh confirmed state", writable(fixture.coordinator))

        fixture.bridges.last().emitReady()
        runCurrent()
        assertTrue("the fresh session confirms its own snapshot", writable(fixture.coordinator))
    }

    @Test
    fun anExplicitRetryKeepsTheSameTargetsReadOnlySnapshotUntilTimeoutButNeverTransfersIt() = runTest {
        val fixture = fixture(listOf(realA3954(), realA3954(OTHER_ADDRESS)))
        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()
        fixture.bridges.last().emitReady()
        runCurrent()
        val confirmed = (fixture.coordinator.sessionView.value.connection as ModularConnection.Ready).snapshot

        fixture.bridges.emitFailure()
        runCurrent()
        fixture.coordinator.requestSessionReopen(expectedRevision = fixture.coordinator.sessionState.value.sequence)
        runCurrent()

        val retrying = fixture.coordinator.sessionView.value.connection as? ModularConnection.Reconnecting
        assertEquals(confirmed, retrying?.lastConfirmed)
        assertFalse(writable(fixture.coordinator))

        advanceTimeBy(WINDOW)
        runCurrent()
        val failed = fixture.coordinator.sessionView.value.connection as ModularConnection.Failed
        assertEquals(confirmed, failed.lastConfirmed)
        assertTrue(failed.failure is ModularSessionFailure.Timeout)
        assertFalse(writable(fixture.coordinator))

        fixture.coordinator.requestSavedDeviceOpen(OTHER_ADDRESS)
        runCurrent()
        assertTrue(fixture.coordinator.sessionView.value.connection is ModularConnection.Connecting)
        advanceTimeBy(WINDOW)
        runCurrent()
        assertNull((fixture.coordinator.sessionView.value.connection as ModularConnection.Failed).lastConfirmed)
    }

    @Test
    fun aSavedDeviceRetryKeepsTheReadOnlySnapshotDuringDiscoveryAndItsTimeout() = runTest {
        var discoveryBlocked = false
        val fixture = fixture(
            listOf(realA3954()),
            discovery = FixedDiscovery {
                if (discoveryBlocked) awaitCancellation()
                RfcommServiceDiscovery.Discovered(listOf(SERVICE_UUID))
            },
        )
        val confirmed = confirmSavedDeviceThenFail(fixture)

        discoveryBlocked = true
        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()

        val retrying = fixture.coordinator.sessionView.value.connection as? ModularConnection.Reconnecting
        assertEquals(confirmed, retrying?.lastConfirmed)
        assertFalse(writable(fixture.coordinator))
        assertEquals(1, fixture.bridges.created.size)

        advanceTimeBy(WINDOW)
        runCurrent()
        val failed = fixture.coordinator.sessionView.value.connection as ModularConnection.Failed
        assertTrue(failed.failure is ModularSessionFailure.Timeout)
        assertEquals(confirmed, failed.lastConfirmed)
        assertFalse(writable(fixture.coordinator))
    }

    @Test
    fun aSavedDeviceRetryKeepsTheReadOnlySnapshotAfterDiscoveryRefuses() = runTest {
        var reported: RfcommServiceDiscovery = RfcommServiceDiscovery.Discovered(listOf(SERVICE_UUID))
        val fixture = fixture(listOf(realA3954()), discovery = FixedDiscovery { reported })
        val confirmed = confirmSavedDeviceThenFail(fixture)

        reported = RfcommServiceDiscovery.Unavailable
        repeat(2) {
            fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
            runCurrent()

            val failed = fixture.coordinator.sessionView.value.connection as ModularConnection.Failed
            assertEquals(
                ModularSessionFailure.Transport(ModularIoStage.CONNECT, ModularTransportFailure.UNAVAILABLE),
                failed.failure,
            )
            assertEquals(confirmed, failed.lastConfirmed)
            assertFalse(writable(fixture.coordinator))
            assertEquals(1, fixture.bridges.created.size)
        }

        reported = RfcommServiceDiscovery.Discovered(listOf(SERVICE_UUID))
        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()
        val retrying = fixture.coordinator.sessionView.value.connection as? ModularConnection.Reconnecting
        assertEquals(confirmed, retrying?.lastConfirmed)
        assertFalse(writable(fixture.coordinator))

        fixture.bridges.last().emitReady()
        runCurrent()
        assertTrue(writable(fixture.coordinator))
    }

    @Test
    fun aSavedDeviceRetryDropsTheSnapshotIfTheServiceAtTheSameAddressChanges() = runTest {
        var reported: RfcommServiceDiscovery = RfcommServiceDiscovery.Discovered(listOf(D1202_UUID))
        val fixture = fixture(listOf(realA3954()), discovery = FixedDiscovery { reported })
        confirmSavedDeviceThenFail(fixture)

        reported = RfcommServiceDiscovery.Unavailable
        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()

        reported = RfcommServiceDiscovery.Discovered(listOf(D1202C_UUID))
        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()

        assertEquals(D1202C_UUID, fixture.bridges.last().openRealTargets.single().serviceUuid)
        assertEquals(ModularConnection.Connecting, fixture.coordinator.sessionView.value.connection)
        assertFalse(writable(fixture.coordinator))
    }

    @Test
    fun aSavedDeviceRetryDropsTheRealSnapshotIfTheSameAddressBecomesADemo() = runTest {
        var reported: RfcommServiceDiscovery = RfcommServiceDiscovery.Discovered(listOf(SERVICE_UUID))
        val devices = mutableListOf(realA3954())
        val fixture = fixture(devices, discovery = FixedDiscovery { reported })
        confirmSavedDeviceThenFail(fixture)

        reported = RfcommServiceDiscovery.Unavailable
        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()

        devices[0] = PairedDevice(ADDRESS, "SoundcoreA3954", true)
        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()

        assertEquals(1, fixture.bridges.last().openDemoCount)
        assertEquals(0, fixture.bridges.last().openRealCount)
        assertNull(fixture.coordinator.activeTargetAddress())
        assertEquals(ModularConnection.Connecting, fixture.coordinator.sessionView.value.connection)
        assertFalse(writable(fixture.coordinator))
    }

    @Test
    fun aSavedDeviceRetryKeepsTheSnapshotOfTheServiceConfirmedByAutomaticRecovery() = runTest {
        var reported = listOf(D1202_UUID)
        val fixture = fixture(
            listOf(realA3954()),
            discovery = FixedDiscovery { RfcommServiceDiscovery.Discovered(reported) },
        )
        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()
        fixture.bridges.last().emitReady()
        runCurrent()

        reported = listOf(D1202C_UUID)
        fixture.bridges.emitFailure()
        runCurrent()
        val recovered = fixture.bridges.last()
        assertEquals(D1202C_UUID, recovered.openRealTargets.single().serviceUuid)
        recovered.emitReady(mode = ModularSoundMode.NORMAL)
        runCurrent()
        val confirmed = (fixture.coordinator.sessionView.value.connection as ModularConnection.Ready).snapshot
        recovered.emit(failedView(recovered.current.revision + 1uL, ACCESS_DENIED, lastConfirmed = confirmed))
        runCurrent()

        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()

        assertEquals(D1202C_UUID, fixture.bridges.last().openRealTargets.single().serviceUuid)
        val retrying = fixture.coordinator.sessionView.value.connection as? ModularConnection.Reconnecting
        assertEquals(confirmed, retrying?.lastConfirmed)
        assertFalse(writable(fixture.coordinator))
    }

    @Test
    fun aStaleReopenRequestIsDroppedBeforeItCanReplaceTheSession() = runTest {
        val fixture = fixture(listOf(realA3954()))
        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()
        fixture.bridges.last().emitReady()
        runCurrent()
        assertTrue(writable(fixture.coordinator))
        val staleRevision = fixture.coordinator.sessionState.value.sequence - 1

        fixture.coordinator.requestSessionReopen(expectedRevision = staleRevision)
        runCurrent()

        assertEquals("a stale reopen opens no second session", 1, fixture.bridges.created.size)
        assertTrue(writable(fixture.coordinator))
    }

    @Test
    fun repeatedOpenOfTheActiveSavedDeviceRepublishesAFreshCampaignKeyAndSequence() = runTest {
        val fixture = fixture(listOf(realA3954()))
        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()
        fixture.bridges.last().emitReady()
        runCurrent()
        val first = fixture.coordinator.sessionState.value

        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()

        val republished = fixture.coordinator.sessionState.value
        assertEquals("the active target keeps its one socket", 1, fixture.bridges.created.size)
        assertTrue("the reattach publishes a fresh surface sequence", republished.sequence > first.sequence)
        assertTrue("the reattach publishes a fresh campaign key", republished.targetKey > first.targetKey)
        assertTrue(fixture.coordinator.sessionView.value.connection is ModularConnection.Ready)
        assertTrue(writable(fixture.coordinator))
    }

    @Test
    fun activeTargetAddressIsPublishedOnlyForARealRfcommTarget() = runTest {
        val demo = fixture(listOf(PairedDevice(ADDRESS, "SoundcoreA3954", true)))
        demo.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()
        assertEquals(null, demo.coordinator.activeTargetAddress())
        demo.bridges.last().emitReady()
        runCurrent()
        assertEquals(null, demo.coordinator.activeTargetAddress())

        val real = fixture(listOf(realA3954()))
        real.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()
        assertEquals(ADDRESS.lowercase(), real.coordinator.activeTargetAddress())
        real.bridges.last().emitReady()
        runCurrent()
        assertEquals(ADDRESS.lowercase(), real.coordinator.activeTargetAddress())
    }

    @Test
    fun aPresenceEventDoesNotStartASessionWhenAutoConnectIsOff() = runTest {
        val fixture = fixture(listOf(realA3954()), autoConnect = { false })

        fixture.coordinator.requestSavedDeviceOpen(ADDRESS, fromSystemEvent = true)
        runCurrent()

        assertTrue(fixture.bridges.created.isEmpty())
    }

    @Test
    fun anActiveRealSessionRecoversWithAutoConnectOffAndExplicitDisconnectCancelsIt() = runTest {
        var enabled = true
        val fixture = fixture(listOf(realA3954()), autoConnect = { enabled })
        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()
        fixture.bridges.last().emitReady()
        runCurrent()
        assertTrue(writable(fixture.coordinator))

        // The autoconnect switch is off when the link drops: the active session still recovers.
        enabled = false
        fixture.bridges.emitFailure()
        runCurrent()

        val recovering = fixture.coordinator.sessionView.value.connection as ModularConnection.Reconnecting
        assertEquals(snapshot(), recovering.lastConfirmed)
        assertEquals(DISCONNECTED_FAILURE, recovering.failure)
        assertEquals("the recovery attempt is the same real target", 2, fixture.bridges.created.size)
        val recovery = fixture.bridges.last()
        assertEquals(1, recovery.openRealCount)
        assertEquals(0, recovery.openDemoCount)
        assertEquals(ADDRESS.lowercase(), recovery.openRealTargets.single().macAddress)

        val disconnect = backgroundScope.launch { fixture.coordinator.disconnectSession() }
        runCurrent()
        assertTrue(disconnect.isCompleted)
        assertFalse(fixture.service.isOpen)
        assertEquals(ModularConnection.Closed, fixture.coordinator.sessionView.value.connection)
        val closing = fixture.bridges.last()
        assertEquals(1, closing.closeCount)
        assertEquals(0, closing.activeRegistrations)
        assertEquals(1, closing.registrationUnsubscribes)
        assertTrue(closing.destroyed)

        val attempts = fixture.bridges.created.size
        advanceTimeBy(WINDOW * 2)
        runCurrent()
        assertEquals("an explicit disconnect cancels the pending recovery", attempts, fixture.bridges.created.size)
    }

    @Test
    fun theRecoveryWindowOfARealTargetEndsWithTheConfirmedSnapshotTheCauseAndRetry() = runTest {
        val fixture = fixture(listOf(realA3954()), autoConnect = { false })
        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()
        fixture.bridges.last().emitReady()
        runCurrent()
        assertTrue(writable(fixture.coordinator))

        fixture.bridges.emitFailure()
        runCurrent()
        assertTrue(fixture.coordinator.sessionView.value.connection is ModularConnection.Reconnecting)

        advanceTimeBy(WINDOW)
        runCurrent()

        val failed = fixture.coordinator.sessionView.value.connection as ModularConnection.Failed
        assertEquals(DISCONNECTED_FAILURE, failed.failure)
        assertEquals(snapshot(), failed.lastConfirmed)
        assertFalse("writes must wait for a fresh synchronization", writable(fixture.coordinator))
        val attemptsAtTimeout = fixture.bridges.created.size
        advanceTimeBy(WINDOW)
        runCurrent()
        assertEquals("no attempt starts after the window", attemptsAtTimeout, fixture.bridges.created.size)

        // The shared Retry action of the screen, notification and widget retries the same saved target.
        fixture.coordinator.requestSessionOpen()
        runCurrent()
        assertEquals(attemptsAtTimeout + 1, fixture.bridges.created.size)
        val retried = fixture.bridges.last()
        assertEquals(1, retried.openRealCount)
        assertEquals(0, retried.openDemoCount)
        assertEquals(ADDRESS.lowercase(), retried.openRealTargets.single().macAddress)

        retried.emitReady()
        runCurrent()
        assertTrue(writable(fixture.coordinator))
    }

    @Test
    fun aDeniedPermissionIsATypedTerminalCauseAndOpensNoSocket() = runTest {
        val fixture = fixture(
            listOf(realA3954()),
            discovery = FixedDiscovery(RfcommServiceDiscovery.PermissionDenied),
        )

        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()

        val failed = fixture.coordinator.sessionView.value.connection as ModularConnection.Failed
        assertEquals(ACCESS_DENIED, failed.failure)
        assertEquals(null, failed.lastConfirmed)
        assertTrue("a denied permission opens no session and no socket", fixture.bridges.created.isEmpty())
        assertEquals("the resolver asked the phone and got the typed denial", 1, fixture.discovery.requested.size)

        advanceTimeBy(WINDOW * 2)
        runCurrent()
        assertTrue(fixture.bridges.created.isEmpty())
    }

    @Test
    fun anUnavailableDeviceIsATypedRefusalBeforeAnySocket() = runTest {
        val fixture = fixture(
            listOf(realA3954()),
            discovery = FixedDiscovery(RfcommServiceDiscovery.Unavailable),
        )

        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()

        val failed = fixture.coordinator.sessionView.value.connection as ModularConnection.Failed
        assertEquals(
            ModularSessionFailure.Transport(ModularIoStage.CONNECT, ModularTransportFailure.UNAVAILABLE),
            failed.failure,
        )
        assertEquals(null, failed.lastConfirmed)
        assertTrue("no socket is opened without a resolved target", fixture.bridges.created.isEmpty())

        advanceTimeBy(WINDOW * 2)
        runCurrent()
        assertTrue(fixture.bridges.created.isEmpty())
    }

    @Test
    fun aDemoRecordOpensOnlyTheExplicitDemoAndReadsNoRfcommUuid() = runTest {
        val fixture = fixture(
            listOf(PairedDevice(ADDRESS, "SoundcoreA3954", true)),
            discovery = FixedDiscovery(RfcommServiceDiscovery.PermissionDenied),
        )

        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()

        assertEquals(1, fixture.bridges.created.size)
        assertEquals(1, fixture.bridges.last().openDemoCount)
        assertEquals(0, fixture.bridges.last().openRealCount)
        assertTrue("the explicit demo must not read Bluetooth service UUIDs", fixture.discovery.requested.isEmpty())

        fixture.bridges.last().emitReady()
        runCurrent()
        assertTrue(writable(fixture.coordinator))
    }

    @Test
    fun aDemoRecordOfAnotherModelIsRefusedInsteadOfOpeningTheA3954OrLegacyPath() = runTest {
        val fixture = fixture(listOf(PairedDevice(ADDRESS, "SoundcoreA3062", true)))

        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()

        val failed = fixture.coordinator.sessionView.value.connection as ModularConnection.Failed
        assertEquals(
            ModularSessionFailure.Transport(ModularIoStage.CONNECT, ModularTransportFailure.UNAVAILABLE),
            failed.failure,
        )
        assertTrue("a non-A3954 demo opens neither the A3954 simulator nor a socket", fixture.bridges.created.isEmpty())

        advanceTimeBy(WINDOW * 2)
        runCurrent()
        assertTrue(fixture.bridges.created.isEmpty())
    }

    @Test
    fun aLostSessionSnapshotAndTokenAreClearedWhenAnotherDeviceIsSelected() = runTest {
        val devices = listOf(realA3954(), realA3954(OTHER_ADDRESS))
        val fixture = fixture(devices)
        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()
        fixture.bridges.last().emitReady()
        runCurrent()
        assertTrue(writable(fixture.coordinator))
        val tokenA = fixture.coordinator.sessionState.value.sessionToken
        assertTrue("the ready session has a token", tokenA != null)

        fixture.bridges.emitFailure()
        runCurrent()
        assertTrue(fixture.coordinator.sessionView.value.connection is ModularConnection.Reconnecting)
        advanceTimeBy(WINDOW)
        runCurrent()
        val lost = fixture.coordinator.sessionView.value.connection as ModularConnection.Failed
        assertEquals(snapshot(), lost.lastConfirmed)
        assertEquals(tokenA, fixture.coordinator.sessionState.value.sessionToken)

        fixture.coordinator.requestSavedDeviceOpen(OTHER_ADDRESS)
        runCurrent()

        assertTrue(fixture.coordinator.sessionView.value.connection is ModularConnection.Connecting)
        assertEquals(
            "the token of the lost device must not survive the switch",
            null,
            fixture.coordinator.sessionState.value.sessionToken,
        )
        val second = fixture.bridges.last()
        assertEquals(OTHER_ADDRESS.lowercase(), second.openRealTargets.single().macAddress)

        second.emit(failedView(second.current.revision + 1uL, DISCONNECTED_FAILURE, lastConfirmed = null))
        runCurrent()
        assertTrue(fixture.coordinator.sessionView.value.connection is ModularConnection.Connecting)
        advanceTimeBy(WINDOW)
        runCurrent()
        val failed = fixture.coordinator.sessionView.value.connection as ModularConnection.Failed
        assertEquals(null, failed.lastConfirmed)
        assertEquals(null, fixture.coordinator.sessionState.value.sessionToken)
    }

    @Test
    fun aFailedResolutionOfAnotherDeviceReleasesTheOldSessionAndItsSnapshot() = runTest {
        val devices = listOf(realA3954(), realA3954(OTHER_ADDRESS))
        val discovery = FixedDiscovery { mac ->
            if (mac.equals(OTHER_ADDRESS, ignoreCase = true)) {
                RfcommServiceDiscovery.PermissionDenied
            } else {
                RfcommServiceDiscovery.Discovered(listOf(SERVICE_UUID))
            }
        }
        val fixture = fixture(devices, discovery = discovery)
        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()
        fixture.bridges.last().emitReady()
        runCurrent()
        assertTrue(writable(fixture.coordinator))
        val first = fixture.bridges.last()
        val firstTargetKey = fixture.coordinator.sessionState.value.targetKey

        fixture.coordinator.requestSavedDeviceOpen(OTHER_ADDRESS)
        runCurrent()

        val failed = fixture.coordinator.sessionView.value.connection as ModularConnection.Failed
        assertEquals(ACCESS_DENIED, failed.failure)
        assertEquals(null, failed.lastConfirmed)
        assertEquals(null, fixture.coordinator.sessionState.value.sessionToken)
        assertTrue(
            "a refused new target also advances the campaign key",
            fixture.coordinator.sessionState.value.targetKey > firstTargetKey,
        )
        assertEquals(1, first.closeCount)
        assertFalse(fixture.service.isOpen)
        assertEquals(1, fixture.bridges.created.size)
    }

    @Test
    fun aRecoveryAttemptDoesNotResolveTheTargetAgain() = runTest {
        val devices = mutableListOf(PairedDevice(ADDRESS, "SoundcoreA3954", true))
        val discovery = FixedDiscovery { error("the explicit demo must not read RFCOMM UUIDs") }
        val fixture = fixture(devices, discovery = discovery)
        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()
        assertEquals(1, fixture.bridges.last().openDemoCount)
        assertEquals(0, fixture.bridges.last().openRealCount)
        assertTrue(discovery.requested.isEmpty())

        // The saved record disappears while the session is active: the recovery attempt keeps the demo
        // target that was resolved for this campaign instead of choosing a real target.
        devices.clear()
        fixture.bridges.last().emitReady()
        runCurrent()
        fixture.bridges.emitFailure()
        runCurrent()

        assertEquals(2, fixture.bridges.created.size)
        assertEquals(1, fixture.bridges.last().openDemoCount)
        assertEquals(0, fixture.bridges.last().openRealCount)
        assertTrue("no attempt re-resolves the resolved target", discovery.requested.isEmpty())
    }

    @Test
    fun d1202AndD1202cAreSelectedByTheReportedUuidInTheRealTarget() = runTest {
        val savedD1202 = PairedDevice(ADDRESS, "SoundcoreD1202", false)
        val fixture = fixture(
            listOf(savedD1202),
            discovery = FixedDiscovery(RfcommServiceDiscovery.Discovered(listOf(D1202C_UUID))),
        )

        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()

        val target = fixture.bridges.last().openRealTargets.single()
        assertEquals(D1202C_UUID, target.serviceUuid)
    }

    @Test
    fun recoveryReResolvesTheCurrentRealServiceUuidInsteadOfReusingTheOldOne() = runTest {
        var reported = listOf(D1202C_UUID)
        val discovery = FixedDiscovery { RfcommServiceDiscovery.Discovered(reported) }
        val fixture = fixture(
            listOf(PairedDevice(ADDRESS, "SoundcoreD1202", false)),
            discovery = discovery,
        )

        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()
        val first = fixture.bridges.last()
        assertEquals(D1202C_UUID, first.openRealTargets.single().serviceUuid)
        first.emitReady()
        runCurrent()
        assertTrue(writable(fixture.coordinator))

        // On recovery the device now reports the other family UUID. The
        // attempt must use the current metadata, never the previous UUID.
        reported = listOf(D1202_UUID)
        fixture.bridges.emitFailure()
        runCurrent()

        assertEquals(2, fixture.bridges.created.size)
        val recovery = fixture.bridges.last()
        assertEquals(1, recovery.openRealCount)
        assertEquals(0, recovery.openDemoCount)
        assertEquals(ADDRESS.lowercase(), recovery.openRealTargets.single().macAddress)
        assertEquals(D1202_UUID, recovery.openRealTargets.single().serviceUuid)
        assertEquals(listOf(ADDRESS.lowercase(), ADDRESS.lowercase()), discovery.requested)

        recovery.emitReady()
        runCurrent()
        assertTrue(writable(fixture.coordinator))
    }

    @Test
    fun contradictoryFamilyUuidsArePropagatedAsAnAmbiguousRealTarget() = runTest {
        val fixture = fixture(
            listOf(PairedDevice(ADDRESS, "SoundcoreD1202", false)),
            discovery = FixedDiscovery(
                RfcommServiceDiscovery.Discovered(listOf(D1202C_UUID, D1202_UUID)),
            ),
        )

        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()

        val target = fixture.bridges.last().openRealTargets.single()
        assertEquals(D1202C_UUID, target.serviceUuid)
        assertTrue("both recorded family UUIDs mark the target ambiguous", target.ambiguousModel)
    }

    @Test
    fun switchingToAnotherDeviceDuringAPhoneLinkRecoveryReleasesTheRecoveringAttempt() = runTest {
        val devices = listOf(realA3954(), realA3954(OTHER_ADDRESS))
        val fixture = fixture(devices)
        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()
        fixture.bridges.last().emitReady()
        runCurrent()
        assertTrue(writable(fixture.coordinator))

        // The phone link returned and the coordinator is reopening the same target.
        fixture.coordinator.requestSessionReopen(expectedRevision = fixture.coordinator.sessionState.value.sequence)
        runCurrent()
        assertEquals("the phone link return opened one fresh attempt", 2, fixture.bridges.created.size)
        val recovering = fixture.bridges.last()

        // The user selects another device before the recovering attempt confirms anything.
        fixture.coordinator.requestSavedDeviceOpen(OTHER_ADDRESS)
        runCurrent()

        assertEquals(
            "the recovering attempt is released before the other device opens",
            3,
            fixture.bridges.created.size,
        )
        assertEquals(OTHER_ADDRESS.lowercase(), fixture.bridges.last().openRealTargets.single().macAddress)
        assertEquals(1, recovering.closeCount)
        assertEquals(0, recovering.activeRegistrations)
        assertTrue(recovering.destroyed)
        assertTrue(fixture.coordinator.sessionView.value.connection is ModularConnection.Connecting)
        assertFalse("the other device is not writable before its own confirmation", writable(fixture.coordinator))

        // A late confirmation of the replaced attempt never reaches the new device.
        recovering.emitReady()
        runCurrent()
        assertFalse(writable(fixture.coordinator))
        assertTrue(fixture.coordinator.sessionView.value.connection is ModularConnection.Connecting)

        fixture.bridges.last().emitReady()
        runCurrent()
        assertTrue(writable(fixture.coordinator))
        assertEquals(OTHER_ADDRESS.lowercase(), fixture.coordinator.activeTargetAddress())
    }

    @Test
    fun closingTheSessionReleasesTheSocketAndReopeningUsesExactlyOneFreshSession() = runTest {
        val fixture = fixture(listOf(realA3954()))
        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()
        val first = fixture.bridges.last()
        first.emitReady()
        runCurrent()
        assertTrue(writable(fixture.coordinator))

        val closed = backgroundScope.launch { fixture.coordinator.disconnectSession() }
        runCurrent()
        assertTrue(closed.isCompleted)
        assertEquals("closing releases the socket", 1, first.closeCount)
        assertEquals("closing releases the one subscription", 0, first.activeRegistrations)
        assertEquals(1, first.registrationUnsubscribes)
        assertTrue(first.destroyed)
        assertFalse(fixture.service.isOpen)

        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()
        assertEquals("reopening creates exactly one fresh session", 2, fixture.bridges.created.size)
        val reopened = fixture.bridges.last()
        assertEquals(1, reopened.openRealCount)
        assertEquals(ADDRESS.lowercase(), reopened.openRealTargets.single().macAddress)
        assertFalse("the reopened session is not writable before its fresh Ready", writable(fixture.coordinator))
        reopened.emitReady()
        runCurrent()
        assertTrue(writable(fixture.coordinator))
        assertTrue(fixture.service.isOpen)
    }

    @Test
    fun theCoordinatorExposesTheRealRfcommTargetAddressAndClearsItOnDisconnect() = runTest {
        val fixture = fixture(listOf(realA3954()))
        assertNull(fixture.coordinator.activeTargetAddress())

        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()
        assertEquals(ADDRESS.lowercase(), fixture.coordinator.activeTargetAddress())

        fixture.bridges.last().emitReady()
        runCurrent()
        assertEquals(ADDRESS.lowercase(), fixture.coordinator.activeTargetAddress())

        val disconnect = backgroundScope.launch { fixture.coordinator.disconnectSession() }
        runCurrent()
        assertTrue(disconnect.isCompleted)
        assertNull(fixture.coordinator.activeTargetAddress())
    }

    @Test
    fun theDemoTargetExposesNoRealListAddress() = runTest {
        val fixture = fixture(listOf(PairedDevice(ADDRESS, "SoundcoreA3954", true)))

        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()

        assertEquals(1, fixture.bridges.last().openDemoCount)
        assertNull(fixture.coordinator.activeTargetAddress())
    }

    @Test
    fun lastAudioProfileLossPausesRfcommUntilAudioReturnsAndAReopenedSessionSynchronizes() = runTest {
        val address = canonicalMacAddress(ADDRESS)
        val linked = PhoneLinkSignals(
            access = BluetoothAccess.Ready,
            profileAddresses = setOf(address),
            aclAddresses = setOf(address),
        )
        val monitor = FakePhoneLinkMonitor(linked)
        val fixture = fixture(listOf(realA3954()), phoneLinkMonitor = monitor)
        val coordinator = fixture.coordinator
        coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()
        val first = fixture.bridges.last()
        first.emitReady()
        runCurrent()
        val previousToken = coordinator.sessionState.value.sessionToken
        val confirmed = (coordinator.sessionView.value.connection as ModularConnection.Ready).snapshot

        // Android Settings disconnects both audio profiles. No ACL or RFCOMM loss is reported.
        monitor.signals.value = linked.copy(profileAddresses = emptySet(), audioDisconnectedAddresses = setOf(address))
        runCurrent()

        val paused = coordinator.sessionView.value.connection as? ModularConnection.Reconnecting
        assertEquals(confirmed, paused?.lastConfirmed)
        assertFalse(writable(coordinator))
        assertTrue("short profile transitions keep the old socket briefly", fixture.service.isOpen)
        advanceTimeBy(1_500.milliseconds)
        runCurrent()

        val waiting = coordinator.sessionView.value.connection as? ModularConnection.Failed
        assertEquals(DISCONNECTED_FAILURE, waiting?.failure)
        assertEquals(confirmed, waiting?.lastConfirmed)
        assertFalse(fixture.service.isOpen)
        assertEquals(1, first.closeCount)
        coordinator.requestSessionOpen()
        coordinator.requestSessionReopen()
        coordinator.requestSavedDeviceOpen(ADDRESS)
        coordinator.requestSavedDeviceOpen(ADDRESS, fromSystemEvent = true)
        advanceTimeBy(WINDOW)
        runCurrent()
        assertEquals("no opening or retry while audio is disconnected", 1, fixture.bridges.created.size)

        val waitingRevision = coordinator.sessionState.value.sequence
        monitor.signals.value = linked
        coordinator.requestSessionReopen(expectedRevision = waitingRevision, fromPhoneLinkReturn = true)
        coordinator.requestSavedDeviceOpen(ADDRESS, fromSystemEvent = true)
        runCurrent()
        assertEquals(2, fixture.bridges.created.size)
        assertFalse("old confirmed values cannot enable writes", writable(coordinator))
        first.emitReady()
        runCurrent()
        assertFalse("a late revision of the released session cannot enable writes", writable(coordinator))

        fixture.bridges.last().emitReady()
        runCurrent()
        assertTrue(writable(coordinator))
        assertTrue(previousToken != coordinator.sessionState.value.sessionToken)
    }

    @Test
    fun coalescedAudioLossAndReturnStillReplaceTheReadySessionOnce() = runTest {
        val address = canonicalMacAddress(ADDRESS)
        val linked = PhoneLinkSignals(BluetoothAccess.Ready, profileAddresses = setOf(address))
        val monitor = FakePhoneLinkMonitor(linked)
        val fixture = fixture(listOf(realA3954()), phoneLinkMonitor = monitor)
        val coordinator = fixture.coordinator
        coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()
        val first = fixture.bridges.last()
        first.emitReady()
        runCurrent()
        val previousToken = coordinator.sessionState.value.sessionToken

        // A codec transition can finish before the StateFlow collector gets another turn.
        val disconnected = linked.copy(
            profileAddresses = emptySet(),
            audioDisconnectedAddresses = setOf(address),
            audioLossEpochs = mapOf(address to 1L),
        )
        monitor.signals.value = disconnected
        monitor.signals.value = linked.copy(audioLossEpochs = disconnected.audioLossEpochs)
        runCurrent()

        assertEquals(2, fixture.bridges.created.size)
        assertEquals(1, first.closeCount)
        assertFalse(writable(coordinator))
        fixture.bridges.last().emitReady()
        runCurrent()
        advanceTimeBy(1_500.milliseconds)
        runCurrent()
        assertEquals("the cancelled grace timer cannot open or close another session", 2, fixture.bridges.created.size)
        assertTrue(writable(coordinator))
        assertTrue(previousToken != coordinator.sessionState.value.sessionToken)
    }

    @Test
    fun aWriteAlreadyWaitingForTheServiceDispatcherCannotUseTheSocketDuringGrace() = runTest {
        val address = canonicalMacAddress(ADDRESS)
        val linked = PhoneLinkSignals(BluetoothAccess.Ready, profileAddresses = setOf(address))
        val monitor = FakePhoneLinkMonitor(linked)
        val fixture = fixture(listOf(realA3954()), phoneLinkMonitor = monitor)
        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()
        val first = fixture.bridges.last()
        first.emitReady()
        runCurrent()
        val token = requireNotNull(fixture.coordinator.sessionState.value.sessionToken)

        val write = backgroundScope.async(start = CoroutineStart.UNDISPATCHED) {
            runCatching { fixture.service.setLdac(true, token) }
        }
        assertFalse(write.isCompleted)
        monitor.signals.value = linked.copy(profileAddresses = emptySet(), audioDisconnectedAddresses = setOf(address))
        runCurrent()

        assertTrue("the old socket still exists within grace", fixture.service.isOpen)
        assertTrue("the queued action never reaches the native bridge", first.ldacWrites.isEmpty())
        assertTrue(write.await().exceptionOrNull() is ModularSessionNotOpenException)
    }

    @Test
    fun audioLossDuringLocalAdapterNameReadDoesNotOpenTheNativeSocket() = runTest {
        val address = canonicalMacAddress(ADDRESS)
        val linked = PhoneLinkSignals(BluetoothAccess.Ready, profileAddresses = setOf(address))
        val monitor = FakePhoneLinkMonitor(linked)
        val fixture = fixture(
            listOf(realA3954()),
            phoneLinkMonitor = monitor,
            localSourceName = {
                monitor.signals.value = linked.copy(
                    profileAddresses = emptySet(),
                    audioDisconnectedAddresses = setOf(address),
                )
                null
            },
        )
        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()

        val abandoned = fixture.bridges.last()
        assertEquals(0, abandoned.openRealCount)
        assertTrue(abandoned.destroyed)
        assertFalse(fixture.service.isOpen)
    }

    @Test
    fun audioLossWhileResolvingARealDevicesUuidWaitsForReturnAndRestartsDiscovery() = runTest {
        val address = canonicalMacAddress(ADDRESS)
        val linked = PhoneLinkSignals(BluetoothAccess.Ready, profileAddresses = setOf(address))
        val monitor = FakePhoneLinkMonitor(linked)
        var discoveryAttempts = 0
        val discovery = FixedDiscovery {
            discoveryAttempts += 1
            if (discoveryAttempts == 1) awaitCancellation()
            RfcommServiceDiscovery.Discovered(listOf(SERVICE_UUID))
        }
        val fixture = fixture(listOf(realA3954()), discovery = discovery, phoneLinkMonitor = monitor)
        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()
        assertEquals(1, discoveryAttempts)

        monitor.signals.value = linked.copy(profileAddresses = emptySet(), audioDisconnectedAddresses = setOf(address))
        advanceTimeBy(WINDOW)
        runCurrent()
        assertTrue(fixture.bridges.created.isEmpty())
        assertEquals(1, discoveryAttempts)

        monitor.signals.value = linked
        runCurrent()
        assertEquals(2, discoveryAttempts)
        assertEquals(1, fixture.bridges.last().openRealCount)
    }

    @Test
    fun explicitDisconnectWhileAudioIsPausedWinsAgainstItsReturnAndTheSystemEvent() = runTest {
        val address = canonicalMacAddress(ADDRESS)
        val linked = PhoneLinkSignals(BluetoothAccess.Ready, profileAddresses = setOf(address))
        val monitor = FakePhoneLinkMonitor(linked)
        val fixture = fixture(listOf(realA3954()), phoneLinkMonitor = monitor)
        val coordinator = fixture.coordinator
        coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()
        val first = fixture.bridges.last()
        first.emitReady()
        runCurrent()

        monitor.signals.value = linked.copy(profileAddresses = emptySet(), audioDisconnectedAddresses = setOf(address))
        runCurrent()
        coordinator.disconnectSession()
        monitor.signals.value = linked
        coordinator.requestSavedDeviceOpen(ADDRESS, fromSystemEvent = true)
        coordinator.requestSavedDeviceOpen(ADDRESS, fromSystemEvent = true)
        advanceTimeBy(WINDOW)
        runCurrent()

        assertEquals(ModularConnection.Closed, coordinator.sessionView.value.connection)
        assertEquals(1, first.closeCount)
        assertEquals(1, fixture.bridges.created.size)

        coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()
        assertEquals("the user can select the device again once audio returns", 2, fixture.bridges.created.size)
    }

    @Test
    fun failSelectionClearsTheActiveTargetAddressAndReleasesThePreviousSession() = runTest {
        val fixture = fixture(listOf(realA3954()))
        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()
        fixture.bridges.last().emitReady()
        runCurrent()
        assertEquals(ADDRESS.lowercase(), fixture.coordinator.activeTargetAddress())
        val first = fixture.bridges.last()

        // The address has no saved record: the resolver fails before any socket opens.
        fixture.coordinator.requestSavedDeviceOpen(OTHER_ADDRESS)
        runCurrent()

        assertNull("a failed selection leaves no active target address", fixture.coordinator.activeTargetAddress())
        assertEquals("the failed selection opens no socket", 1, fixture.bridges.created.size)
        assertEquals(1, first.closeCount)
        assertFalse(fixture.service.isOpen)
        val failed = fixture.coordinator.sessionView.value.connection as ModularConnection.Failed
        assertEquals(
            ModularSessionFailure.Transport(ModularIoStage.CONNECT, ModularTransportFailure.DEVICE_NOT_FOUND),
            failed.failure,
        )
        assertFalse(writable(fixture.coordinator))
    }

    @Test
    fun aFailedSelectionWithoutAPreviousSessionNeverExposesATargetAddress() = runTest {
        val fixture = fixture(listOf(realA3954()))

        fixture.coordinator.requestSavedDeviceOpen(OTHER_ADDRESS)
        runCurrent()

        assertNull(fixture.coordinator.activeTargetAddress())
        assertTrue(fixture.bridges.created.isEmpty())
        assertTrue(fixture.coordinator.sessionView.value.connection is ModularConnection.Failed)
    }

    @Test
    fun aRepeatedManualOpenOfTheActiveRfcommTargetDoesNotOpenAnotherSocket() = runTest {
        val fixture = fixture(listOf(realA3954()))
        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()
        fixture.bridges.last().emitReady()
        runCurrent()
        val first = fixture.bridges.last()

        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()

        assertEquals("the live target keeps its single RFCOMM socket", 1, fixture.bridges.created.size)
        assertEquals(1, fixture.bridges.created.single().openRealCount)
        assertEquals(0, first.closeCount)
        assertEquals(ADDRESS.lowercase(), fixture.coordinator.activeTargetAddress())
        assertTrue(writable(fixture.coordinator))
    }

    private fun realA3954(address: String = ADDRESS) = PairedDevice(address, "SoundcoreA3954", false)

    private fun TestScope.confirmSavedDeviceThenFail(fixture: Fixture): ModularSnapshot {
        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()
        val bridge = fixture.bridges.last()
        bridge.emitReady()
        runCurrent()
        val confirmed = (fixture.coordinator.sessionView.value.connection as ModularConnection.Ready).snapshot

        bridge.emit(failedView(bridge.current.revision + 1uL, ACCESS_DENIED, lastConfirmed = confirmed))
        runCurrent()
        val failed = fixture.coordinator.sessionView.value.connection as ModularConnection.Failed
        assertEquals(confirmed, failed.lastConfirmed)
        return confirmed
    }

    private fun TestScope.fixture(
        devices: List<PairedDevice>,
        discovery: FixedDiscovery = FixedDiscovery(RfcommServiceDiscovery.Discovered(listOf(SERVICE_UUID))),
        autoConnect: () -> Boolean = { true },
        connector: AndroidRfcommConnector = FakeConnector(),
        phoneLinkMonitor: FakePhoneLinkMonitor? = null,
        localSourceName: (() -> String?)? = null,
    ): Fixture {
        val bridges = FakeModularSessions()
        val service = ModularDeviceService(
            StandardTestDispatcher(testScheduler),
            bridges,
            { connector },
            localSourceName = localSourceName,
        )
        val coordinator = AutoConnectCoordinator(
            isAutoConnectEnabled = autoConnect,
            session = service,
            scope = backgroundScope,
            targetResolver = ModularTargetResolver({ devices }, discovery),
            phoneLinkSignals = phoneLinkMonitor?.snapshot,
        )
        return Fixture(bridges, service, coordinator, discovery)
    }

    private fun ready(coordinator: AutoConnectCoordinator, service: ModularDeviceService): Boolean =
        coordinator.sessionView.value.connection is ModularConnection.Ready &&
            service.sessionView.value.connection is ModularConnection.Ready

    private fun writable(coordinator: AutoConnectCoordinator): Boolean =
        DemoSessionUiState(view = coordinator.sessionView.value.toSessionView()).canChangeMode

    private data class Fixture(
        val bridges: FakeModularSessions,
        val service: ModularDeviceService,
        val coordinator: AutoConnectCoordinator,
        val discovery: FixedDiscovery,
    )

    private class FixedDiscovery(private val result: suspend (String) -> RfcommServiceDiscovery) :
        RfcommServiceDiscoverySource {
        val requested = mutableListOf<String>()

        constructor(result: RfcommServiceDiscovery) : this({ result })

        override suspend fun serviceUuids(macAddress: String): RfcommServiceDiscovery {
            requested += macAddress
            return result(macAddress)
        }
    }

    private class FakeConnector : AndroidRfcommConnector {
        override suspend fun open(target: ModularRfcommTarget, link: AndroidRfcommLink): ModularRfcommService =
            error("the fake bridge does not open a platform socket")

        override suspend fun write(data: ByteArray) = error("the fake bridge does not write")

        override fun closeSocket() = Unit
    }

    private companion object {
        const val ADDRESS = "AA:BB:CC:DD:EE:FF"
        const val OTHER_ADDRESS = "AA:BB:CC:DD:EE:11"

        val D1202_UUID: UUID = UUID.fromString("0cf12d31-fac3-4553-bd80-d6832e7d1202")
        val SERVICE_UUID: UUID = UUID.fromString("0cf12d31-fac3-4553-bd80-d6832e7d1202")
        val D1202C_UUID: UUID = UUID.fromString("0cf12d31-fac3-4553-bd80-d6832e71202c")

        val WINDOW = 30.seconds

        val ACCESS_DENIED = ModularSessionFailure.Transport(
            ModularIoStage.CONNECT,
            ModularTransportFailure.ACCESS_DENIED,
        )
    }
}
