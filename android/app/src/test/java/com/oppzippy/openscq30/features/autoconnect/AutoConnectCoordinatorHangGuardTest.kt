package com.oppzippy.openscq30.features.autoconnect

import com.oppzippy.openscq30.features.modular.DISCONNECTED_FAILURE
import com.oppzippy.openscq30.features.modular.FakeModularSessionBridge
import com.oppzippy.openscq30.features.modular.FakeModularSessions
import com.oppzippy.openscq30.features.modular.ModularDeviceService
import com.oppzippy.openscq30.features.modular.ModularPilotUiState
import com.oppzippy.openscq30.features.modular.connectingView
import com.oppzippy.openscq30.features.modular.failedView
import com.oppzippy.openscq30.features.modular.readyView
import com.oppzippy.openscq30.features.modular.snapshot
import com.oppzippy.openscq30.features.modular.toPilotView
import com.oppzippy.openscq30.features.soundcoredevice.ModularTargetResolver
import com.oppzippy.openscq30.features.soundcoredevice.RfcommServiceDiscovery
import com.oppzippy.openscq30.features.soundcoredevice.RfcommServiceDiscoverySource
import com.oppzippy.openscq30.lib.bindings.AndroidRfcommConnector
import com.oppzippy.openscq30.lib.bindings.AndroidRfcommLink
import com.oppzippy.openscq30.lib.bindings.ModularConnection
import com.oppzippy.openscq30.lib.bindings.ModularIoStage
import com.oppzippy.openscq30.lib.bindings.ModularRfcommService
import com.oppzippy.openscq30.lib.bindings.ModularRfcommTarget
import com.oppzippy.openscq30.lib.bindings.ModularSessionFailure
import com.oppzippy.openscq30.lib.bindings.ModularTransportFailure
import com.oppzippy.openscq30.lib.wrapper.PairedDevice
import java.util.UUID
import java.util.concurrent.TimeUnit
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Deterministic regressions of the connecting hang guard.
 *
 * Time is virtual and every session revision is driven by the fake bridge, so each state of a hung
 * connection (blocked transport open, opened transport without synchronization, Connecting without
 * events, Active + Connecting) must end in a typed failure, a fresh attempt or a user retry within the
 * recovery window. The MAC addresses are synthetic markers.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class AutoConnectCoordinatorHangGuardTest {
    @Test
    fun aFastConnectionReachesReadyInsideTheWindow() = runTest {
        val bridges = FakeModularSessions()
        val service = service(bridges)
        val coordinator = coordinator(service)

        coordinator.requestSessionOpen()
        runCurrent()
        assertEquals(1, bridges.created.size)
        assertTrue(coordinator.sessionView.value.connection is ModularConnection.Connecting)
        assertFalse(writable(coordinator))

        bridges.last().emitReady()
        runCurrent()

        assertTrue(ready(coordinator, service))
        assertTrue(writable(coordinator))
        assertEquals(1, bridges.created.size)
        assertEquals(1, bridges.last().activeRegistrations)
        assertFalse(bridges.last().destroyed)
    }

    @Test
    fun aTransportOpenThatNeverReturnsCannotHideTheWindowTimeout() = runTest {
        val bridge = FakeModularSessionBridge()
        bridge.armOpenGate()
        val service = ModularDeviceService(Dispatchers.IO) { bridge }
        val coordinator = AutoConnectCoordinator(
            isAutoConnectEnabled = { true },
            session = service,
            scope = backgroundScope,
            recoveryWindow = WINDOW,
        )

        try {
            coordinator.requestSessionOpen()
            runCurrent()
            assertTrue("the attempt reached the transport open", bridge.awaitOpenEntered())

            advanceTimeBy(WINDOW)
        runCurrent()
        val failed = coordinator.sessionView.value.connection as ModularConnection.Failed
        assertEquals(TIMEOUT, failed.failure)
        assertEquals(1, bridge.openCount)

        // A repeated request is bounded too and cannot start a second overlapping open.
        coordinator.requestSessionOpen(expectedRevision = coordinator.pilotState.value.sequence)
        runCurrent()
        assertEquals("the stuck open is not repeated in parallel", 1, bridge.openCount)
        assertTrue(coordinator.sessionView.value.connection is ModularConnection.Connecting)
        advanceTimeBy(WINDOW)
        runCurrent()
        assertTrue(coordinator.sessionView.value.connection is ModularConnection.Failed)
        assertEquals(1, bridge.openCount)

            // The native call finally returns: the queued cleanup releases the late session and registration.
            bridge.releaseOpen()
            awaitUntil { bridge.destroyed }
            assertFalse(service.isOpen)
            assertEquals(0, bridge.activeRegistrations)
            assertEquals(1, bridge.subscribeCount)
            assertEquals(1, bridge.closeCount)
            assertTrue(coordinator.sessionView.value.connection is ModularConnection.Failed)
        } finally {
            bridge.releaseOpen()
        }
    }

    @Test
    fun anOpenTransportWithoutTheFirstSynchronizationTimesOut() = runTest {
        val bridges = FakeModularSessions()
        val service = service(bridges)
        val coordinator = coordinator(service)

        coordinator.requestSessionOpen()
        runCurrent()
        val bridge = bridges.last()
        bridge.emit(connectingView(bridge.current.revision + 1uL, bridge.generation.toULong()))
        runCurrent()

        assertTrue(coordinator.sessionView.value.connection is ModularConnection.Connecting)
        advanceTimeBy(29.seconds)
        runCurrent()
        assertTrue(
            "the attempt is still inside the recovery window",
            coordinator.sessionView.value.connection is ModularConnection.Connecting,
        )

        advanceTimeBy(2.seconds)
        runCurrent()
        val failed = coordinator.sessionView.value.connection as ModularConnection.Failed
        assertEquals(TIMEOUT, failed.failure)
        assertEquals(1, bridges.created.size)
        assertEquals(0, bridge.activeRegistrations)
        assertTrue(bridge.destroyed)
    }

    @Test
    fun aConnectingSessionWithoutFurtherEventsNeverStaysConnecting() = runTest {
        val bridges = FakeModularSessions()
        val service = service(bridges)
        val coordinator = coordinator(service)

        coordinator.requestSessionOpen()
        runCurrent()
        assertTrue(coordinator.sessionView.value.connection is ModularConnection.Connecting)

        advanceTimeBy(WINDOW)
        runCurrent()

        val failed = coordinator.sessionView.value.connection as ModularConnection.Failed
        assertEquals(TIMEOUT, failed.failure)
        assertEquals(1, bridges.created.size)
        assertFalse(service.isOpen)
        assertTrue(bridges.last().destroyed)
        assertEquals(0, bridges.last().activeRegistrations)
    }

    @Test
    fun anActiveSessionThatReturnsToConnectingStartsBoundedRecovery() = runTest {
        val bridges = FakeModularSessions()
        val service = service(bridges)
        val coordinator = coordinator(service)

        coordinator.requestSessionOpen()
        runCurrent()
        val first = bridges.last()
        first.emitReady()
        runCurrent()
        assertTrue(ready(coordinator, service))

        first.emit(connectingView(first.current.revision + 1uL, first.generation.toULong()))
        runCurrent()

        assertTrue(coordinator.sessionView.value.connection is ModularConnection.Reconnecting)
        assertEquals("the unsettled active session starts one fresh attempt", 2, bridges.created.size)
        assertEquals(1, first.closeCount)
        assertEquals(0, first.activeRegistrations)
        assertTrue(first.destroyed)
        assertFalse(writable(coordinator))

        advanceTimeBy(WINDOW)
        runCurrent()
        val failed = coordinator.sessionView.value.connection as ModularConnection.Failed
        assertEquals(TIMEOUT, failed.failure)
        assertEquals(2, bridges.created.size)
        assertEquals(0, bridges.last().activeRegistrations)
        assertTrue(bridges.last().destroyed)
    }

    @Test
    fun aTimedOutAttemptRetriesOnUserRequestAndReachesReady() = runTest {
        val bridges = FakeModularSessions()
        val service = service(bridges)
        val coordinator = coordinator(service)

        coordinator.requestSessionOpen()
        runCurrent()
        advanceTimeBy(WINDOW)
        runCurrent()
        assertTrue(coordinator.sessionView.value.connection is ModularConnection.Failed)
        val first = bridges.last()
        assertEquals(1, first.closeCount)
        assertTrue(first.destroyed)

        coordinator.requestSessionOpen(expectedRevision = coordinator.pilotState.value.sequence)
        runCurrent()
        assertEquals(2, bridges.created.size)
        assertEquals(0, first.activeRegistrations)
        val second = bridges.last()
        assertEquals(1, second.activeRegistrations)
        assertFalse(writable(coordinator))

        second.emitReady()
        runCurrent()
        assertTrue(ready(coordinator, service))
        assertTrue(writable(coordinator))
    }

    @Test
    fun aRepeatedConnectDuringAnAttemptIsControlledAndDoesNotResetTheWindow() = runTest {
        val bridges = FakeModularSessions()
        val service = service(bridges)
        val coordinator = coordinator(service)

        coordinator.requestSessionOpen()
        runCurrent()
        val sequenceBefore = coordinator.pilotState.value.sequence
        val targetKeyBefore = coordinator.pilotState.value.targetKey

        advanceTimeBy(10.seconds)
        runCurrent()
        coordinator.requestSessionOpen()
        coordinator.requestSessionOpen()
        runCurrent()

        assertEquals("a repeated Connect never opens a second connection", 1, bridges.created.size)
        assertTrue(coordinator.pilotState.value.sequence > sequenceBefore)
        assertTrue(coordinator.pilotState.value.targetKey > targetKeyBefore)
        assertTrue(
            "the current attempt stays visible",
            coordinator.sessionView.value.connection is ModularConnection.Connecting,
        )

        // The window was not restarted by the repeat: it still expires 30 s after the attempt began.
        advanceTimeBy(21.seconds)
        runCurrent()
        val failed = coordinator.sessionView.value.connection as ModularConnection.Failed
        assertEquals(TIMEOUT, failed.failure)
        assertEquals(1, bridges.created.size)
    }

    @Test
    fun aLateReadyAfterTimeoutDoesNotChangeTheTypedFailure() = runTest {
        val bridges = FakeModularSessions()
        val service = service(bridges)
        val coordinator = coordinator(service)

        coordinator.requestSessionOpen()
        runCurrent()
        val bridge = bridges.last()
        advanceTimeBy(WINDOW)
        runCurrent()
        val failed = coordinator.sessionView.value.connection as ModularConnection.Failed
        assertEquals(TIMEOUT, failed.failure)

        bridge.emitReady()
        runCurrent()

        val after = coordinator.sessionView.value.connection as ModularConnection.Failed
        assertEquals(TIMEOUT, after.failure)
        assertFalse(service.isOpen)
        assertEquals(1, bridges.created.size)
        assertFalse(writable(coordinator))
    }

    @Test
    fun aLateReadyFromThePreviousGenerationIsIgnored() = runTest {
        val bridges = FakeModularSessions()
        val service = service(bridges)
        val coordinator = coordinator(service)

        coordinator.requestSessionOpen()
        runCurrent()
        val first = bridges.last()
        advanceTimeBy(WINDOW)
        runCurrent()
        assertTrue(coordinator.sessionView.value.connection is ModularConnection.Failed)

        coordinator.requestSessionOpen(expectedRevision = coordinator.pilotState.value.sequence)
        runCurrent()
        assertEquals(2, bridges.created.size)
        val second = bridges.last()
        first.deliverToListener(
            readyView(first.current.revision + 10uL, generation = first.generation.toULong()),
        )
        runCurrent()

        assertTrue(
            "a late Ready of the replaced generation never completes the new attempt",
            coordinator.sessionView.value.connection is ModularConnection.Connecting,
        )
        assertFalse(writable(coordinator))

        second.emitReady()
        runCurrent()
        assertTrue(ready(coordinator, service))
        assertTrue(writable(coordinator))
    }

    @Test
    fun closingTheServiceDuringConnectionReleasesTheAttemptAndCancelsIt() = runTest {
        val bridges = FakeModularSessions()
        val service = service(bridges)
        val coordinator = coordinator(service)

        coordinator.requestSessionOpen()
        runCurrent()
        val bridge = bridges.last()
        assertTrue(coordinator.sessionView.value.connection is ModularConnection.Connecting)

        val close = backgroundScope.launch { coordinator.disconnectSession() }
        runCurrent()

        assertTrue(close.isCompleted)
        assertEquals(1, bridge.closeCount)
        assertEquals(0, bridge.activeRegistrations)
        assertTrue(bridge.destroyed)
        assertFalse(service.isOpen)
        assertTrue(coordinator.sessionView.value.connection is ModularConnection.Closed)

        bridge.deliverToListener(
            readyView(bridge.current.revision + 10uL, generation = bridge.generation.toULong()),
        )
        runCurrent()
        assertTrue(coordinator.sessionView.value.connection is ModularConnection.Closed)
        advanceTimeBy(WINDOW * 2)
        runCurrent()
        assertEquals("a closed attempt is never reopened on its own", 1, bridges.created.size)
    }

    @Test
    fun cancellingWhileTheNativeOpenIsInFlightReleasesTheLateSessionWhenItReturns() = runTest {
        val bridge = FakeModularSessionBridge()
        bridge.armOpenGate()
        val service = ModularDeviceService(Dispatchers.IO) { bridge }
        val coordinator = AutoConnectCoordinator(
            isAutoConnectEnabled = { true },
            session = service,
            scope = backgroundScope,
            recoveryWindow = WINDOW,
        )

        try {
            coordinator.requestSessionOpen()
            runCurrent()
            assertTrue(bridge.awaitOpenEntered())

            val close = backgroundScope.launch { coordinator.disconnectSession() }
            runCurrent()
            assertTrue(coordinator.sessionView.value.connection is ModularConnection.Closed)
            assertFalse("the close waits for the committed open before it returns", close.isCompleted)

            bridge.releaseOpen()
            awaitUntil { close.isCompleted }

            assertFalse(service.isOpen)
            assertTrue(bridge.destroyed)
            assertEquals(0, bridge.activeRegistrations)
            assertEquals(1, bridge.closeCount)
            assertTrue(coordinator.sessionView.value.connection is ModularConnection.Closed)
        } finally {
            bridge.releaseOpen()
        }
    }

    @Test
    fun aBluetoothLossDuringConnectionRecoversOnTheNextAttempt() = runTest {
        val bridges = FakeModularSessions()
        val service = service(bridges)
        val coordinator = coordinator(service)

        coordinator.requestSessionOpen()
        runCurrent()
        val first = bridges.last()
        first.emit(
            failedView(
                revision = first.current.revision + 1uL,
                failure = DISCONNECTED_FAILURE,
                lastConfirmed = null,
                generation = first.generation.toULong(),
            ),
        )
        runCurrent()
        assertTrue(coordinator.sessionView.value.connection is ModularConnection.Connecting)
        assertEquals(1, bridges.created.size)

        advanceTimeBy(RETRY_DELAY)
        runCurrent()
        assertEquals("the recovery attempt opens one fresh session", 2, bridges.created.size)
        assertEquals(1, first.closeCount)
        assertEquals(0, first.activeRegistrations)
        assertTrue(first.destroyed)
        val second = bridges.last()
        assertFalse(writable(coordinator))

        second.emitReady()
        runCurrent()
        assertTrue(ready(coordinator, service))
        assertTrue(writable(coordinator))
        assertEquals(1, second.activeRegistrations)
    }

    @Test
    fun aBluetoothLossDuringConnectionThatDoesNotRecoverEndsInTypedFailure() = runTest {
        val bridges = FakeModularSessions()
        val service = service(bridges)
        val coordinator = coordinator(service)

        coordinator.requestSessionOpen()
        runCurrent()
        val first = bridges.last()
        first.emit(
            failedView(
                revision = first.current.revision + 1uL,
                failure = DISCONNECTED_FAILURE,
                lastConfirmed = null,
                generation = first.generation.toULong(),
            ),
        )
        runCurrent()

        advanceTimeBy(WINDOW)
        runCurrent()
        val failed = coordinator.sessionView.value.connection as ModularConnection.Failed
        assertEquals(DISCONNECTED_FAILURE, failed.failure)
        assertEquals(2, bridges.created.size)
        assertFalse(service.isOpen)
        assertTrue(bridges.created.all { it.activeRegistrations == 0 })
        assertTrue(bridges.created.all { it.destroyed })
    }

    @Test
    fun aTerminalBluetoothLossDuringConnectionEndsImmediatelyWithoutRetrying() = runTest {
        val bridges = FakeModularSessions()
        val service = service(bridges)
        val coordinator = coordinator(service)

        coordinator.requestSessionOpen()
        runCurrent()
        val first = bridges.last()
        first.emit(
            failedView(
                revision = first.current.revision + 1uL,
                failure = ACCESS_DENIED,
                lastConfirmed = null,
                generation = first.generation.toULong(),
            ),
        )
        runCurrent()

        val failed = coordinator.sessionView.value.connection as ModularConnection.Failed
        assertEquals(ACCESS_DENIED, failed.failure)
        assertEquals("a terminal cause starts no retry", 1, bridges.created.size)
        assertTrue(first.destroyed)
        assertEquals(0, first.activeRegistrations)
        advanceTimeBy(WINDOW * 2)
        runCurrent()
        assertEquals(1, bridges.created.size)
        assertFalse(writable(coordinator))
    }

    @Test
    fun noSubscriptionsAreLeakedAcrossRecoveryAndExplicitClose() = runTest {
        val bridges = FakeModularSessions()
        val service = service(bridges)
        val coordinator = coordinator(service)

        coordinator.requestSessionOpen()
        runCurrent()
        val first = bridges.last()
        first.emitReady()
        runCurrent()
        assertTrue(ready(coordinator, service))

        first.emit(failedView(first.current.revision + 1uL, DISCONNECTED_FAILURE, snapshot()))
        runCurrent()
        assertEquals(2, bridges.created.size)
        val second = bridges.last()
        second.emitReady()
        runCurrent()
        assertTrue(ready(coordinator, service))

        val close = backgroundScope.launch { coordinator.disconnectSession() }
        runCurrent()
        assertTrue(close.isCompleted)
        assertFalse(service.isOpen)
        assertTrue(coordinator.sessionView.value.connection is ModularConnection.Closed)
        assertEquals(2, bridges.created.size)
        for (bridge in bridges.created) {
            assertEquals("no bridge keeps a live registration", 0, bridge.activeRegistrations)
            assertTrue(bridge.destroyed)
            assertEquals(bridge.subscribeCount, bridge.registrationUnsubscribes)
            assertEquals(bridge.subscribeCount, bridge.registrationDestroys)
        }
    }

    @Test
    fun switchingTargetDuringConnectionClosesTheFirstBeforeOpeningTheSecond() = runTest {
        val fixture = targetFixture(listOf(realA3954(ADDRESS), realA3954(OTHER_ADDRESS)))

        fixture.coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()
        assertEquals(1, fixture.bridges.created.size)
        val first = fixture.bridges.last()
        assertEquals(1, first.activeRegistrations)
        assertEquals(ADDRESS.lowercase(), fixture.coordinator.activeTargetAddress())

        fixture.coordinator.requestSavedDeviceOpen(OTHER_ADDRESS)
        runCurrent()

        assertEquals(2, fixture.bridges.created.size)
        val second = fixture.bridges.last()
        assertEquals(1, first.closeCount)
        assertEquals(0, first.activeRegistrations)
        assertTrue(first.destroyed)
        assertEquals(1, second.activeRegistrations)
        assertEquals(OTHER_ADDRESS.lowercase(), fixture.coordinator.activeTargetAddress())
        assertEquals(OTHER_ADDRESS.lowercase(), second.openRealTargets.single().macAddress)
        assertFalse(writable(fixture.coordinator))

        val events = fixture.bridges.events
        val firstSubscribe = events.indexOf("subscribe")
        val closeIndex = events.indexOf("close")
        val destroyIndex = events.indexOf("destroy")
        val secondOpen = events.lastIndexOf("openReal")
        assertTrue("the previous socket closes before the new one opens", firstSubscribe < closeIndex)
        assertTrue("the previous registration is destroyed before the new session opens", destroyIndex < secondOpen)
        assertEquals(1, fixture.bridges.created.count { it.activeRegistrations > 0 })

        first.deliverToListener(
            readyView(first.current.revision + 10uL, generation = first.generation.toULong()),
        )
        runCurrent()
        assertTrue(
            "a late Ready of the first target never completes the new attempt",
            fixture.coordinator.sessionView.value.connection is ModularConnection.Connecting,
        )
        assertFalse(writable(fixture.coordinator))

        second.emitReady()
        runCurrent()
        assertTrue(writable(fixture.coordinator))
        assertEquals(OTHER_ADDRESS.lowercase(), fixture.coordinator.activeTargetAddress())
    }

    @Test
    fun aStuckCloseDuringTargetSwitchCannotWedgeTheWindowOfTheNewAttempt() = runTest {
        val bridges = FakeModularSessions()
        val service = ModularDeviceService(Dispatchers.IO, bridges, { FakeConnector() })
        val coordinator = AutoConnectCoordinator(
            isAutoConnectEnabled = { true },
            session = service,
            scope = backgroundScope,
            recoveryWindow = WINDOW,
            targetResolver = ModularTargetResolver(
                { listOf(realA3954(ADDRESS), realA3954(OTHER_ADDRESS)) },
                FixedDiscovery(),
            ),
            closedMode = { true },
        )

        coordinator.requestSavedDeviceOpen(ADDRESS)
        awaitUntil { bridges.created.size == 1 && bridges.last().activeRegistrations == 1 }
        val first = bridges.last()
        first.armCloseGate()
        try {
            coordinator.requestSavedDeviceOpen(OTHER_ADDRESS)
            awaitUntil { first.closeCount == 1 }

            // The old release is stuck in the bridge close. The new attempt still owns its recovery window.
            advanceTimeBy(WINDOW)
            runCurrent()
            val failed = coordinator.sessionView.value.connection as? ModularConnection.Failed
            assertTrue("the new attempt must reach a typed failure", failed != null)
            assertEquals(TIMEOUT, requireNotNull(failed).failure)
            assertEquals("no second session opens while the old socket is not released", 1, bridges.created.size)

            first.releaseClose()
            awaitUntil { first.destroyed }
            assertFalse(service.isOpen)
            assertEquals(0, first.activeRegistrations)
            assertTrue(coordinator.sessionView.value.connection is ModularConnection.Failed)
        } finally {
            first.releaseClose()
        }
    }

    @Test
    fun retryAfterTimeoutNeverOverlapsTheReleasedAttempt() = runTest {
        val bridges = FakeModularSessions()
        val service = service(bridges)
        val coordinator = coordinator(service)

        coordinator.requestSessionOpen()
        runCurrent()
        val first = bridges.last()
        advanceTimeBy(WINDOW)
        runCurrent()
        assertTrue(coordinator.sessionView.value.connection is ModularConnection.Failed)

        coordinator.requestSessionOpen(expectedRevision = coordinator.pilotState.value.sequence)
        runCurrent()
        assertEquals(2, bridges.created.size)
        val events = bridges.events
        assertEquals(listOf("openDemo", "subscribe", "close", "destroy", "openDemo", "subscribe"), events)
        assertEquals(0, first.activeRegistrations)
        assertTrue(first.destroyed)
        assertEquals(1, bridges.last().activeRegistrations)
        assertEquals(1, bridges.created.count { it.activeRegistrations > 0 })
    }

    private fun TestScope.service(bridges: FakeModularSessions) =
        ModularDeviceService(StandardTestDispatcher(testScheduler), bridges)

    private fun TestScope.coordinator(service: ModularDeviceService) = AutoConnectCoordinator(
        isAutoConnectEnabled = { true },
        session = service,
        scope = backgroundScope,
        recoveryWindow = WINDOW,
    )

    private fun TestScope.targetFixture(devices: List<PairedDevice>): TargetFixture {
        val bridges = FakeModularSessions()
        val service = ModularDeviceService(
            StandardTestDispatcher(testScheduler),
            bridges,
            { FakeConnector() },
        )
        val coordinator = AutoConnectCoordinator(
            isAutoConnectEnabled = { true },
            session = service,
            scope = backgroundScope,
            recoveryWindow = WINDOW,
            targetResolver = ModularTargetResolver({ devices }, FixedDiscovery()),
            closedMode = { true },
        )
        return TargetFixture(bridges, service, coordinator)
    }

    private fun TestScope.awaitUntil(predicate: () -> Boolean) {
        val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(10)
        while (!predicate() && System.nanoTime() < deadline) {
            runCurrent()
            Thread.yield()
        }
        runCurrent()
        assertTrue("the expected state was not reached", predicate())
    }

    private fun ready(coordinator: AutoConnectCoordinator, service: ModularDeviceService): Boolean =
        coordinator.sessionView.value.connection is ModularConnection.Ready &&
            service.sessionView.value.connection is ModularConnection.Ready

    private fun writable(coordinator: AutoConnectCoordinator): Boolean =
        ModularPilotUiState(view = coordinator.sessionView.value.toPilotView()).canChangeMode

    private fun realA3954(address: String) = PairedDevice(address, "SoundcoreA3954", false)

    private data class TargetFixture(
        val bridges: FakeModularSessions,
        val service: ModularDeviceService,
        val coordinator: AutoConnectCoordinator,
    )

    private class FixedDiscovery : RfcommServiceDiscoverySource {
        override suspend fun serviceUuids(macAddress: String): RfcommServiceDiscovery =
            RfcommServiceDiscovery.Discovered(listOf(SERVICE_UUID))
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
        val SERVICE_UUID: UUID = UUID.fromString("0cf12d31-fac3-4553-bd80-d6832e7d1202")
        val WINDOW = 30.seconds
        val RETRY_DELAY = 1.seconds
        val TIMEOUT = ModularSessionFailure.Timeout(ModularIoStage.CONNECT)
        val ACCESS_DENIED = ModularSessionFailure.Transport(
            ModularIoStage.CONNECT,
            ModularTransportFailure.ACCESS_DENIED,
        )
    }
}
