package com.oppzippy.openscq30.features.soundcoredevice.service

import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import com.oppzippy.openscq30.features.autoconnect.autoConnectDevice
import com.oppzippy.openscq30.features.modular.FakeModularSessions
import com.oppzippy.openscq30.features.modular.ModularDeviceService
import com.oppzippy.openscq30.features.soundcoredevice.ModularTargetResolver
import com.oppzippy.openscq30.features.soundcoredevice.RfcommServiceDiscovery
import com.oppzippy.openscq30.features.soundcoredevice.RfcommServiceDiscoverySource
import com.oppzippy.openscq30.lib.bindings.AndroidRfcommConnector
import com.oppzippy.openscq30.lib.bindings.ModularConnection
import com.oppzippy.openscq30.lib.bindings.ModularIoStage
import com.oppzippy.openscq30.lib.bindings.ModularSessionFailure
import com.oppzippy.openscq30.lib.bindings.ModularTransportFailure
import com.oppzippy.openscq30.lib.wrapper.PairedDevice
import io.mockk.clearAllMocks
import io.mockk.coEvery
import io.mockk.every
import io.mockk.junit4.MockKRule
import io.mockk.mockk
import io.mockk.verify
import java.util.UUID
import kotlin.coroutines.CoroutineContext
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.withContext
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/**
 * The lifecycle owner `DeviceService` delegates its connection selection and release to.
 *
 * It runs over the real `DeviceConnectionController` (with a scripted native connect), the real
 * `AutoConnectCoordinator`, the real `ModularDeviceService` and the counting fake bridge. The tests pin
 * the backend choice, the legacy→modular handover that must wait for the old socket, superseded
 * selections and the release of the subscription, queue and socket on disconnect/stop. They are the JVM
 * service tests of #422; the phone lifecycle itself stays with the emulator run and #276.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class DeviceServiceConnectionsTest {
    @get:Rule
    val mockkRule = MockKRule(this)

    @After
    fun tearDown() {
        clearAllMocks()
    }

    @Test
    fun closedModeOffUsesTheLegacyPathAndNeverTheModularSession() = runTest {
        val fixture = fixture(listOf(realA3954()), closedMode = { false })

        fixture.connections.select(ADDRESS)
        runCurrent()

        assertEquals(listOf(ADDRESS), fixture.legacyAttempts)
        assertTrue(fixture.bridges.created.isEmpty())
        assertFalse(fixture.connections.modularUsed)
        assertFalse(fixture.service.isOpen)
    }

    @Test
    fun closedModeSelectionOpensTheSavedTargetThroughTheCoordinatorOnly() = runTest {
        val discovery = RecordingDiscovery()
        val fixture = fixture(listOf(realA3954()), closedMode = { true }, discovery = discovery)

        fixture.connections.select(ADDRESS)
        runCurrent()

        assertTrue("the closed mode never opens the legacy path", fixture.legacyAttempts.isEmpty())
        assertEquals(1, fixture.bridges.created.size)
        assertEquals(1, fixture.bridges.last().openRealCount)
        assertEquals(0, fixture.bridges.last().openDemoCount)
        assertEquals(ADDRESS.lowercase(), fixture.bridges.last().openRealTargets.single().macAddress)
        assertTrue(fixture.connections.modularUsed)
        assertTrue(fixture.service.isOpen)
    }

    @Test
    fun theOwnedModularTargetAddressFollowsOwnershipAndIsClearedOnDisconnect() = runTest {
        val fixture = fixture(listOf(realA3954()), closedMode = { true })
        assertNull(fixture.connections.modularTargetAddress.value)

        fixture.connections.select(ADDRESS)
        runCurrent()

        assertEquals(ADDRESS, fixture.connections.modularTargetAddress.value)
        fixture.connections.disconnect()
        runCurrent()
        assertNull(fixture.connections.modularTargetAddress.value)
        assertFalse(fixture.connections.modularActive)
    }

    @Test
    fun closedModeSelectionWaitsForTheBlockingLegacyAttemptBeforeOpeningTheModularTarget() = runTest {
        var closedMode = false
        val order = mutableListOf<String>()
        val releaseGate = CompletableDeferred<Unit>()
        val lateManager = mockk<DeviceConnectionManager>(relaxed = true)
        every { lateManager.sessionStatusFlow } returns MutableStateFlow(SessionConnectionState.Connected)
        every { lateManager.close() } answers { order += "legacy-close" }
        val fixture = fixture(
            devices = listOf(realA3954()),
            closedMode = { closedMode },
            discovery = RecordingDiscovery(onRequest = { order += "discover" }),
            connectDevice = { mac ->
                order += "legacy-connect"
                if (mac == ADDRESS) {
                    withContext(NonCancellable) { releaseGate.await() }
                    lateManager
                } else {
                    newManager()
                }
            },
        )

        fixture.connections.select(ADDRESS)
        runCurrent()
        assertEquals(listOf("legacy-connect"), order)

        closedMode = true
        fixture.connections.select(ADDRESS)
        runCurrent()
        assertEquals("the modular target waits for the cancelled legacy connect", listOf("legacy-connect"), order)
        assertTrue(
            "no modular socket opens while the legacy attempt is still running",
            fixture.bridges.created.isEmpty(),
        )

        releaseGate.complete(Unit)
        runCurrent()

        assertTrue("the late legacy manager is closed", "legacy-close" in order)
        assertTrue(
            "the legacy manager is closed before the modular target is resolved",
            order.indexOf("legacy-close") < order.indexOf("discover"),
        )
        assertEquals(1, fixture.bridges.created.size)
        assertEquals(1, fixture.bridges.last().openRealCount)
        assertEquals(0, fixture.bridges.last().openDemoCount)
    }

    @Test
    fun aSelectionSupersededWhileWaitingForTheLegacyReleaseDoesNotOpenItsSocket() = runTest {
        var closedMode = false
        val releaseGate = CompletableDeferred<Unit>()
        val lateManager = mockk<DeviceConnectionManager>(relaxed = true)
        every { lateManager.sessionStatusFlow } returns MutableStateFlow(SessionConnectionState.Connected)
        val fixture = fixture(
            devices = listOf(realA3954(), realA3954(OTHER_ADDRESS)),
            closedMode = { closedMode },
            connectDevice = { mac ->
                if (mac == ADDRESS) {
                    withContext(NonCancellable) { releaseGate.await() }
                    lateManager
                } else {
                    newManager()
                }
            },
        )

        fixture.connections.select(ADDRESS)
        runCurrent()
        assertEquals(listOf(ADDRESS), fixture.legacyAttempts)

        closedMode = true
        fixture.connections.select(ADDRESS)
        runCurrent()
        closedMode = false
        fixture.connections.select(OTHER_ADDRESS)
        runCurrent()

        releaseGate.complete(Unit)
        runCurrent()

        assertEquals(listOf(ADDRESS, OTHER_ADDRESS), fixture.legacyAttempts)
        assertTrue("the superseded closed-mode selection opens no modular session", fixture.bridges.created.isEmpty())
        assertFalse(fixture.service.isOpen)
    }

    @Test
    fun switchingBackToLegacyWaitsForTheModularReleaseAndDropsASupersededSelection() = runTest {
        var closedMode = true
        val dispatcher = ManualDispatcher()
        val coordinatorScope = CoroutineScope(SupervisorJob() + dispatcher)
        val fixture = fixture(
            devices = listOf(realA3954(), realA3954(OTHER_ADDRESS), realA3954(THIRD_ADDRESS)),
            closedMode = { closedMode },
            coordinatorScope = coordinatorScope,
        )
        try {
            fixture.connections.select(ADDRESS)
            settle(dispatcher)
            fixture.bridges.last().emitReady()
            settle(dispatcher)
            assertTrue(fixture.coordinator.sessionView.value.connection is ModularConnection.Ready)

            closedMode = false
            fixture.connections.select(OTHER_ADDRESS)
            runCurrent()
            assertEquals("the legacy path waits for the modular release", emptyList<String>(), fixture.legacyAttempts)

            fixture.connections.select(THIRD_ADDRESS)
            runCurrent()
            settle(dispatcher)

            assertEquals(listOf(THIRD_ADDRESS), fixture.legacyAttempts)
            assertFalse(fixture.service.isOpen)
        } finally {
            coordinatorScope.cancel()
        }
    }

    @Test
    fun coldPresenceWaitsForServiceOwnershipAndClosesExactlyOnce() = runTest {
        val fixture = fixture(listOf(realA3954()), closedMode = { true })
        fixture.coordinator.requestSessionSystemEvent(ADDRESS)
        runCurrent()
        assertTrue("no owner before service registration", fixture.bridges.created.isEmpty())

        fixture.gate.install(Any(), fixture.connections::submitPresenceOpen)
        fixture.connections.select(ADDRESS, fromSystemEvent = true)
        runCurrent()
        val bridge = fixture.bridges.last()
        bridge.emitReady()
        runCurrent()
        fixture.coordinator.requestSessionSystemEvent(ADDRESS)
        fixture.connections.select(ADDRESS, fromSystemEvent = true)
        runCurrent()
        assertTrue(fixture.connections.modularActive)
        assertEquals(ADDRESS, fixture.connections.modularTargetAddress.value)
        assertTrue(fixture.coordinator.sessionView.value.connection is ModularConnection.Ready)
        assertEquals(1, fixture.bridges.created.size)
        assertEquals(1, bridge.subscribeCount)

        fixture.connections.stop()
        runCurrent()
        assertFalse(fixture.service.isOpen)
        assertNull(fixture.connections.modularTargetAddress.value)
        assertEquals(1, bridge.closeCount)
        assertEquals(0, bridge.activeRegistrations)
    }

    @Test
    fun explicitDisconnectReleasesTheModularSessionSubscriptionQueueAndSocket() = runTest {
        val fixture = fixture(listOf(realA3954()), closedMode = { true })
        fixture.connections.select(ADDRESS)
        runCurrent()
        val bridge = fixture.bridges.last()
        bridge.emitReady()
        runCurrent()
        assertEquals(1, bridge.subscribeCount)
        assertTrue(fixture.coordinator.sessionView.value.connection is ModularConnection.Ready)

        fixture.connections.disconnect()
        runCurrent()

        assertFalse(fixture.service.isOpen)
        assertEquals(ModularConnection.Closed, fixture.coordinator.sessionView.value.connection)
        assertEquals(1, bridge.closeCount)
        assertEquals(0, bridge.activeRegistrations)
        assertEquals(1, bridge.registrationUnsubscribes)
        assertTrue(bridge.destroyed)

        // A second call is a no-op and touches nothing again.
        fixture.connections.disconnect()
        assertEquals(1, bridge.closeCount)
    }

    @Test
    fun aDelayedSurfaceStopCannotCancelANewerServiceSelectionBeforeItReachesTheCoordinator() = runTest {
        val fixture = fixture(listOf(realA3954(), realA3954(OTHER_ADDRESS)), closedMode = { true })
        fixture.connections.select(ADDRESS)
        runCurrent()
        fixture.bridges.last().emitReady()
        runCurrent()
        val serviceSelection = requireNotNull(fixture.connections.modularSelectionForSurfaceDisconnect())
        fixture.coordinator.disconnectSession()
        val closedSequence = fixture.coordinator.pilotState.value.sequence
        assertEquals(ModularConnection.Closed, fixture.coordinator.sessionView.value.connection)

        // Android has already delivered the new start, but the coordinator has yet to see it.
        fixture.connections.select(OTHER_ADDRESS)
        assertEquals(closedSequence, fixture.coordinator.pilotState.value.sequence)
        var stops = 0
        assertFalse(
            fixture.connections.stopAfterSurfaceDisconnect(serviceSelection, closedSequence) {
                stops += 1
                true
            },
        )
        assertEquals(0, stops)
        runCurrent()
        fixture.bridges.last().emitReady()
        runCurrent()
        assertEquals(OTHER_ADDRESS, fixture.connections.modularTargetAddress.value)
        assertTrue(fixture.coordinator.sessionView.value.connection is ModularConnection.Ready)
    }

    @Test
    fun theCurrentSurfaceStopFinishesTheServiceWithoutAnotherCoordinatorDisconnect() = runTest {
        val fixture = fixture(listOf(realA3954()), closedMode = { true })
        fixture.connections.select(ADDRESS)
        runCurrent()
        fixture.bridges.last().emitReady()
        runCurrent()
        val serviceSelection = requireNotNull(fixture.connections.modularSelectionForSurfaceDisconnect())
        fixture.coordinator.disconnectSession()
        val closedSequence = fixture.coordinator.pilotState.value.sequence

        // Android can already have a newer undelivered start and reject stopSelfResult.
        assertFalse(fixture.connections.stopAfterSurfaceDisconnect(serviceSelection, closedSequence) { false })
        assertEquals(serviceSelection, fixture.connections.modularSelectionForSurfaceDisconnect())
        assertTrue(fixture.connections.stopAfterSurfaceDisconnect(serviceSelection, closedSequence) { true })
        fixture.connections.stop()
        runCurrent()

        assertNull(fixture.connections.modularSelectionForSurfaceDisconnect())
        assertNull(fixture.connections.modularTargetAddress.value)
        assertEquals(closedSequence, fixture.coordinator.pilotState.value.sequence)
        assertEquals(1, fixture.bridges.last().closeCount)
    }

    @Test
    fun aSurfaceDisconnectCannotTakeAStopTokenWhileANewerHandoverHasClaimedItsRequest() = runTest {
        val handover = CompletableDeferred<Unit>()
        var holdHandover = false
        val fixture = fixture(
            listOf(realA3954(), realA3954(OTHER_ADDRESS)),
            closedMode = { true },
            onLegacySurfacesReleased = { if (holdHandover) handover.await() },
        )
        fixture.connections.select(ADDRESS)
        runCurrent()
        fixture.bridges.last().emitReady()
        runCurrent()
        assertTrue(fixture.connections.modularSelectionForSurfaceDisconnect() != null)

        holdHandover = true
        fixture.connections.select(OTHER_ADDRESS)
        runCurrent()
        assertEquals(ADDRESS, fixture.connections.modularTargetAddress.value)
        assertNull(fixture.connections.modularSelectionForSurfaceDisconnect())

        handover.complete(Unit)
        runCurrent()
        assertEquals(OTHER_ADDRESS, fixture.connections.modularTargetAddress.value)
        assertTrue(fixture.connections.modularSelectionForSurfaceDisconnect() != null)
    }

    @Test
    fun aRejectedPresenceHandoverStillLetsTheSurfaceStopTheCurrentSession() = runTest {
        val fixture = fixture(listOf(realA3954()), closedMode = { true }, autoConnect = { false })
        fixture.connections.select(ADDRESS)
        runCurrent()
        fixture.bridges.last().emitReady()
        runCurrent()

        assertTrue(fixture.connections.submitPresenceOpen(ADDRESS))
        runCurrent()
        assertEquals(1, fixture.bridges.created.size)
        val serviceSelection = requireNotNull(fixture.connections.modularSelectionForSurfaceDisconnect())
        fixture.coordinator.disconnectSession()
        val closedSequence = fixture.coordinator.pilotState.value.sequence
        assertTrue(fixture.connections.stopAfterSurfaceDisconnect(serviceSelection, closedSequence) { true })
    }

    @Test
    fun stoppingWhileAnAttemptIsInFlightReleasesTheSessionAndItsSubscription() = runTest {
        val fixture = fixture(listOf(realA3954()), closedMode = { true })
        fixture.connections.select(ADDRESS)
        runCurrent()
        val bridge = fixture.bridges.last()
        assertTrue(fixture.service.isOpen)

        fixture.connections.disconnect()
        runCurrent()

        assertFalse(fixture.service.isOpen)
        assertEquals(1, bridge.closeCount)
        assertEquals(0, bridge.activeRegistrations)
        assertTrue(bridge.destroyed)
        advanceTimeBy(WINDOW * 2)
        runCurrent()
        assertEquals("the cancelled attempt opens no later session", 1, fixture.bridges.created.size)
    }

    @Test
    fun aDisconnectCancelsAPendingClosedModeSelectionWaitingForTheLegacyRelease() = runTest {
        var closedMode = false
        val releaseGate = CompletableDeferred<Unit>()
        val lateManager = mockk<DeviceConnectionManager>(relaxed = true)
        every { lateManager.sessionStatusFlow } returns MutableStateFlow(SessionConnectionState.Connected)
        val fixture = fixture(
            devices = listOf(realA3954()),
            closedMode = { closedMode },
            connectDevice = {
                withContext(NonCancellable) { releaseGate.await() }
                lateManager
            },
        )
        fixture.connections.select(ADDRESS)
        runCurrent()
        closedMode = true
        fixture.connections.select(ADDRESS)
        runCurrent()

        val disconnect = backgroundScope.async { fixture.connections.disconnect() }
        runCurrent()
        releaseGate.complete(Unit)
        runCurrent()
        disconnect.await()

        assertTrue("the disconnected selection never opens the modular session", fixture.bridges.created.isEmpty())
        assertFalse(fixture.service.isOpen)
        assertEquals(listOf(ADDRESS), fixture.legacyAttempts)
    }

    @Test
    fun aRealSelectionThatCannotResolveNeverFallsBackToTheLegacyPath() = runTest {
        val discovery = RecordingDiscovery(result = { RfcommServiceDiscovery.PermissionDenied })
        val fixture = fixture(listOf(realA3954()), closedMode = { true }, discovery = discovery)

        fixture.connections.select(ADDRESS)
        runCurrent()

        val failed = fixture.coordinator.sessionView.value.connection as ModularConnection.Failed
        assertEquals(ACCESS_DENIED, failed.failure)
        assertEquals(null, failed.lastConfirmed)
        assertEquals(1, discovery.requested.size)
        assertTrue("a denied selection opens no socket", fixture.bridges.created.isEmpty())
        assertTrue("a failed real selection never falls back to the legacy path", fixture.legacyAttempts.isEmpty())

        advanceTimeBy(WINDOW * 2)
        runCurrent()
        assertTrue(fixture.bridges.created.isEmpty())
        assertTrue(fixture.legacyAttempts.isEmpty())
    }

    @Test
    fun aRealOpenFailureRetriesTheSameModularTargetAndNeverTheLegacyPath() = runTest {
        val fixture = fixture(listOf(realA3954()), closedMode = { true })
        fixture.bridges.failNextOpen(IllegalStateException("the socket could not be opened"))

        fixture.connections.select(ADDRESS)
        runCurrent()
        advanceTimeBy(WINDOW)
        runCurrent()

        assertTrue(fixture.coordinator.sessionView.value.connection is ModularConnection.Failed)
        assertTrue(fixture.legacyAttempts.isEmpty())
        assertTrue(fixture.bridges.created.isNotEmpty())
        assertTrue(fixture.bridges.created.all { it.openRealCount == 1 && it.openDemoCount == 0 })
        assertTrue(
            fixture.bridges.created.all { it.openRealTargets.single().macAddress == ADDRESS.lowercase() },
        )
    }

    @Test
    fun anExplicitDemoRecordSelectsTheVirtualDemoThroughTheComponent() = runTest {
        val fixture = fixture(
            listOf(PairedDevice(ADDRESS, "SoundcoreA3954", true)),
            closedMode = { true },
        )

        fixture.connections.select(ADDRESS)
        runCurrent()

        assertEquals(1, fixture.bridges.created.size)
        assertEquals(1, fixture.bridges.last().openDemoCount)
        assertEquals(0, fixture.bridges.last().openRealCount)
        assertTrue(fixture.legacyAttempts.isEmpty())
    }

    @Test
    fun switchingBackToLegacyReleasesTheSessionBeforeTheLegacySocketOpens() = runTest {
        var closedMode = true
        val fixture = fixture(listOf(realA3954()), closedMode = { closedMode })
        fixture.connections.select(ADDRESS)
        runCurrent()
        val bridge = fixture.bridges.last()
        bridge.emitReady()
        runCurrent()
        assertTrue(fixture.coordinator.sessionView.value.connection is ModularConnection.Ready)

        closedMode = false
        fixture.connections.select(ADDRESS)
        runCurrent()

        assertFalse(fixture.service.isOpen)
        assertEquals(1, bridge.closeCount)
        assertTrue(bridge.destroyed)
        assertEquals(listOf(ADDRESS), fixture.legacyAttempts)
        assertFalse("the legacy backend owns the connection again", fixture.connections.modularActive)
    }

    @Test
    fun aPresenceEventWithAnActiveLegacyConnectionWaitsForItsReleaseBeforeOpeningTheModularSession() = runTest {
        var closedMode = false
        val events = mutableListOf<String>()
        val releaseGate = CompletableDeferred<Unit>()
        val lateManager = mockk<DeviceConnectionManager>(relaxed = true)
        every { lateManager.sessionStatusFlow } returns MutableStateFlow(SessionConnectionState.Connected)
        every { lateManager.close() } answers { events += "legacy-close" }
        val fixture = fixture(
            devices = listOf(realA3954()),
            closedMode = { closedMode },
            discovery = RecordingDiscovery(onRequest = { events += "discover" }),
            connectDevice = { mac ->
                events += "legacy-connect"
                if (mac == ADDRESS) {
                    withContext(NonCancellable) { releaseGate.await() }
                    lateManager
                } else {
                    newManager()
                }
            },
            surfaces = events,
            installGate = true,
        )

        fixture.connections.select(ADDRESS)
        runCurrent()
        assertTrue("legacy-connect" in events)
        assertTrue(fixture.bridges.created.isEmpty())

        closedMode = true
        fixture.coordinator.requestSessionSystemEvent(ADDRESS)
        runCurrent()
        assertFalse("no modular socket opens while the legacy attempt still runs", "discover" in events)
        assertTrue("the presence open waits for the legacy attempt to release", fixture.bridges.created.isEmpty())

        releaseGate.complete(Unit)
        runCurrent()

        assertTrue(
            "the legacy connection is released before the modular target is resolved",
            events.indexOf("legacy-close") < events.indexOf("discover"),
        )
        assertTrue(
            "the surfaces move to modular only after the legacy release",
            events.indexOf("legacy-close") < events.indexOf("released"),
        )
        assertTrue(events.indexOf("released") < events.indexOf("discover"))
        assertEquals(1, fixture.bridges.created.size)
        assertEquals(1, fixture.bridges.last().openRealCount)
        assertEquals("the legacy connection was attempted once", listOf(ADDRESS), fixture.legacyAttempts)

        // The presence path starts DeviceService as well; its selection joins the already opening target.
        fixture.connections.select(ADDRESS)
        runCurrent()
        assertEquals(
            "the service start joins the presence attempt instead of a second socket",
            1,
            fixture.bridges.created.size,
        )
        fixture.bridges.last().emitReady()
        runCurrent()
        assertTrue(fixture.coordinator.sessionView.value.connection is ModularConnection.Ready)
    }

    @Test
    fun theAutoConnectServicePresencePathUsesTheSameHandoverAsAManualSelection() = runTest {
        var closedMode = false
        val events = mutableListOf<String>()
        val releaseGate = CompletableDeferred<Unit>()
        val lateManager = mockk<DeviceConnectionManager>(relaxed = true)
        every { lateManager.sessionStatusFlow } returns MutableStateFlow(SessionConnectionState.Connected)
        every { lateManager.close() } answers { events += "legacy-close" }
        val fixture = fixture(
            devices = listOf(realA3954()),
            closedMode = { closedMode },
            discovery = RecordingDiscovery(onRequest = { events += "discover" }),
            connectDevice = { mac ->
                events += "legacy-connect"
                if (mac == ADDRESS) {
                    withContext(NonCancellable) { releaseGate.await() }
                    lateManager
                } else {
                    newManager()
                }
            },
            surfaces = events,
            installGate = true,
        )
        val legacyCoordinator = AutoConnectCoordinator(
            isAutoConnectEnabled = { true },
            associatedAddresses = { listOf(ADDRESS) },
            savedDevices = { listOf(realA3954()) },
            connect = autoConnectDevice(
                startDeviceService = { mac -> fixture.connections.select(mac, fromSystemEvent = true) },
                requestPilotSession = fixture.coordinator::requestSessionSystemEvent,
            ),
        )

        // A legacy connection is active; its native connect is still finishing.
        legacyCoordinator.handleConnectedDevice(ADDRESS)
        runCurrent()
        assertTrue("legacy-connect" in events)
        assertTrue(fixture.bridges.created.isEmpty())

        // The presence event arrives in the closed mode while the old legacy socket is still alive.
        closedMode = true
        legacyCoordinator.handleConnectedDevice(ADDRESS)
        runCurrent()
        assertTrue("no modular socket opens before the legacy release", fixture.bridges.created.isEmpty())
        assertEquals(
            "the presence path did not attempt a second legacy connect",
            listOf(ADDRESS),
            fixture.legacyAttempts,
        )

        releaseGate.complete(Unit)
        runCurrent()

        assertTrue(events.indexOf("legacy-close") < events.indexOf("discover"))
        assertTrue(events.indexOf("legacy-close") < events.indexOf("released"))
        assertEquals("exactly one modular session opens", 1, fixture.bridges.created.size)
        assertEquals(1, fixture.bridges.last().openRealCount)
        assertEquals("no second legacy connect is attempted", listOf(ADDRESS), fixture.legacyAttempts)
    }

    @Test
    fun theConnectedOwnerFlagFollowsTheBackendNotTheClosedModePreference() = runTest {
        var closedMode = true
        val fixture = fixture(listOf(realA3954()), closedMode = { closedMode })
        fixture.connections.select(ADDRESS)
        runCurrent()
        assertTrue("the modular session owns the connection", fixture.connections.modularActive)

        closedMode = false
        runCurrent()
        assertTrue("switching the preference off does not change the owner", fixture.connections.modularActive)

        // The connected state follows the owner, not the preference or a stale legacy flag.
        assertFalse(connectionConnected(modularOwnsConnection = true, modularReady = false, legacyConnected = true))
        assertTrue(connectionConnected(modularOwnsConnection = true, modularReady = true, legacyConnected = false))
        assertFalse(connectionConnected(modularOwnsConnection = false, modularReady = true, legacyConnected = false))
        assertTrue(connectionConnected(modularOwnsConnection = false, modularReady = false, legacyConnected = true))
        assertFalse(
            connectionConnected(
                modularOwnsConnection = true,
                modularReady = true,
                legacyConnected = false,
                phoneLinkBlocked = true,
            ),
        )

        fixture.connections.disconnect()
        runCurrent()
        assertFalse("disconnect drops the modular ownership", fixture.connections.modularActive)
    }

    @Test
    fun aDisconnectWhileWaitingForTheLegacyReleaseLeavesTheLegacySurfacesAlone() = runTest {
        var closedMode = false
        val events = mutableListOf<String>()
        val releaseGate = CompletableDeferred<Unit>()
        val lateManager = mockk<DeviceConnectionManager>(relaxed = true)
        every { lateManager.sessionStatusFlow } returns MutableStateFlow(SessionConnectionState.Connected)
        every { lateManager.close() } answers { events += "legacy-close" }
        val fixture = fixture(
            devices = listOf(realA3954()),
            closedMode = { closedMode },
            connectDevice = {
                withContext(NonCancellable) { releaseGate.await() }
                lateManager
            },
            surfaces = events,
        )
        fixture.connections.select(ADDRESS)
        runCurrent()
        closedMode = true
        fixture.connections.select(ADDRESS)
        runCurrent()

        val disconnect = backgroundScope.async { fixture.connections.disconnect() }
        runCurrent()
        releaseGate.complete(Unit)
        runCurrent()
        disconnect.await()

        assertTrue("the legacy manager is closed", "legacy-close" in events)
        assertFalse("the superseded modular handover must not release the legacy surfaces", "released" in events)
        assertTrue(fixture.bridges.created.isEmpty())
    }

    @Test
    fun theLegacyConnectionGateHandsPresenceOnlyToTheNewestRegisteredService() {
        val gate = LegacyConnectionGate()
        val seen = mutableListOf<String>()
        val first = Any()
        val second = Any()
        gate.install(first) { mac ->
            seen += "first:$mac"
            true
        }
        gate.install(second) { mac ->
            seen += "second:$mac"
            true
        }
        assertTrue(gate.submitPresenceOpen("A"))
        gate.remove(first) // a replaced service must not clear the current registration
        assertTrue(gate.submitPresenceOpen("B"))
        gate.remove(second)
        assertFalse("without a registered service the coordinator opens itself", gate.submitPresenceOpen("C"))

        assertEquals(listOf("second:A", "second:B"), seen)
    }

    @Test
    fun aDisconnectWhileAPresenceOpenWaitsForTheLegacyReleaseOpensNothing() = runTest {
        var closedMode = false
        val events = mutableListOf<String>()
        val releaseGate = CompletableDeferred<Unit>()
        val lateManager = mockk<DeviceConnectionManager>(relaxed = true)
        every { lateManager.sessionStatusFlow } returns MutableStateFlow(SessionConnectionState.Connected)
        every { lateManager.close() } answers { events += "legacy-close" }
        val fixture = fixture(
            devices = listOf(realA3954()),
            closedMode = { closedMode },
            discovery = RecordingDiscovery(onRequest = { events += "discover" }),
            connectDevice = { mac ->
                events += "legacy-connect"
                if (mac == ADDRESS) {
                    withContext(NonCancellable) { releaseGate.await() }
                    lateManager
                } else {
                    newManager()
                }
            },
            surfaces = events,
            installGate = true,
        )
        fixture.connections.select(ADDRESS)
        runCurrent()
        closedMode = true
        fixture.coordinator.requestSessionSystemEvent(ADDRESS)
        runCurrent()
        assertTrue(fixture.bridges.created.isEmpty())

        val disconnect = backgroundScope.async { fixture.connections.disconnect() }
        runCurrent()
        releaseGate.complete(Unit)
        runCurrent()
        disconnect.await()

        assertTrue("legacy-close" in events)
        assertFalse("the invalidated presence request takes no modular ownership", fixture.connections.modularActive)
        assertFalse("the invalidated presence request releases no legacy surfaces", "released" in events)
        assertTrue("the invalidated presence request opens no modular session", fixture.bridges.created.isEmpty())
        assertFalse(fixture.service.isOpen)
    }

    @Test
    fun switchingToLegacyWhileAPresenceOpenWaitsForTheLegacyReleaseOpensNoModularSocket() = runTest {
        var closedMode = false
        val events = mutableListOf<String>()
        val releaseGate = CompletableDeferred<Unit>()
        val lateManager = mockk<DeviceConnectionManager>(relaxed = true)
        every { lateManager.sessionStatusFlow } returns MutableStateFlow(SessionConnectionState.Connected)
        every { lateManager.close() } answers { events += "legacy-close" }
        val fixture = fixture(
            devices = listOf(realA3954(), realA3954(OTHER_ADDRESS)),
            closedMode = { closedMode },
            discovery = RecordingDiscovery(onRequest = { events += "discover" }),
            connectDevice = { mac ->
                events += "legacy-connect"
                if (mac == ADDRESS) {
                    withContext(NonCancellable) { releaseGate.await() }
                    lateManager
                } else {
                    newManager()
                }
            },
            surfaces = events,
            installGate = true,
        )
        fixture.connections.select(ADDRESS)
        runCurrent()
        closedMode = true
        fixture.coordinator.requestSessionSystemEvent(ADDRESS)
        runCurrent()
        assertTrue(fixture.bridges.created.isEmpty())

        closedMode = false
        fixture.connections.select(OTHER_ADDRESS)
        runCurrent()
        releaseGate.complete(Unit)
        runCurrent()

        assertTrue("legacy-close" in events)
        assertFalse("the superseded presence request takes no modular ownership", fixture.connections.modularActive)
        assertFalse("the superseded presence request releases no legacy surfaces", "released" in events)
        assertTrue("the superseded presence request opens no modular socket", fixture.bridges.created.isEmpty())
        assertEquals(listOf(ADDRESS, OTHER_ADDRESS), fixture.legacyAttempts)
    }

    @Test
    fun turningAutoConnectOffDuringThePresenceReleaseAbortsTheOpen() = runTest {
        var closedMode = false
        var autoConnect = true
        val events = mutableListOf<String>()
        val releaseGate = CompletableDeferred<Unit>()
        val lateManager = mockk<DeviceConnectionManager>(relaxed = true)
        every { lateManager.sessionStatusFlow } returns MutableStateFlow(SessionConnectionState.Connected)
        every { lateManager.close() } answers { events += "legacy-close" }
        val fixture = fixture(
            devices = listOf(realA3954()),
            closedMode = { closedMode },
            discovery = RecordingDiscovery(onRequest = { events += "discover" }),
            connectDevice = {
                withContext(NonCancellable) { releaseGate.await() }
                lateManager
            },
            surfaces = events,
            installGate = true,
            autoConnect = { autoConnect },
        )
        fixture.connections.select(ADDRESS)
        runCurrent()
        closedMode = true
        fixture.coordinator.requestSessionSystemEvent(ADDRESS)
        runCurrent()
        assertTrue(fixture.bridges.created.isEmpty())

        autoConnect = false
        releaseGate.complete(Unit)
        runCurrent()

        assertTrue("legacy-close" in events)
        assertTrue(
            "autoconnect turned off during the legacy release must not open a modular session",
            fixture.bridges.created.isEmpty(),
        )
        assertFalse("a rejected presence takes no modular ownership", fixture.connections.modularActive)
        assertFalse("a rejected presence releases no legacy surfaces", "released" in events)
        assertFalse(fixture.service.isOpen)
    }

    @Test
    fun turningClosedModeOffDuringThePresenceReleaseAbortsTheOpen() = runTest {
        var closedMode = false
        val events = mutableListOf<String>()
        val releaseGate = CompletableDeferred<Unit>()
        val lateManager = mockk<DeviceConnectionManager>(relaxed = true)
        every { lateManager.sessionStatusFlow } returns MutableStateFlow(SessionConnectionState.Connected)
        every { lateManager.close() } answers { events += "legacy-close" }
        val fixture = fixture(
            devices = listOf(realA3954()),
            closedMode = { closedMode },
            discovery = RecordingDiscovery(onRequest = { events += "discover" }),
            connectDevice = {
                withContext(NonCancellable) { releaseGate.await() }
                lateManager
            },
            surfaces = events,
            installGate = true,
        )
        fixture.connections.select(ADDRESS)
        runCurrent()
        closedMode = true
        fixture.coordinator.requestSessionSystemEvent(ADDRESS)
        runCurrent()

        closedMode = false
        releaseGate.complete(Unit)
        runCurrent()

        assertTrue("legacy-close" in events)
        assertFalse("turning closed mode off during the wait takes no ownership", fixture.connections.modularActive)
        assertFalse("released" in events)
        assertTrue(fixture.bridges.created.isEmpty())
        assertFalse(fixture.service.isOpen)
    }

    @Test
    fun aFailedLegacyReleaseOpensNoModularSessionAndIsReported() = runTest {
        var closedMode = false
        val events = mutableListOf<String>()
        val failures = mutableListOf<Exception>()
        val badManager = mockk<DeviceConnectionManager>(relaxed = true)
        every { badManager.sessionStatusFlow } returns MutableStateFlow(SessionConnectionState.Connected)
        every { badManager.close() } throws IllegalStateException("the socket could not be closed")
        val fixture = fixture(
            devices = listOf(realA3954()),
            closedMode = { closedMode },
            discovery = RecordingDiscovery(onRequest = { events += "discover" }),
            connectDevice = { badManager },
            surfaces = events,
            installGate = true,
            releaseFailures = failures,
        )
        fixture.connections.select(ADDRESS)
        runCurrent()
        closedMode = true
        fixture.coordinator.requestSessionSystemEvent(ADDRESS)
        runCurrent()

        assertEquals("the failed legacy release is reported", 1, failures.size)
        assertFalse("a failed release takes no modular ownership", fixture.connections.modularActive)
        assertFalse("a failed release releases no legacy surfaces", "released" in events)
        assertTrue("a failed legacy release opens no modular session", fixture.bridges.created.isEmpty())
        assertFalse(fixture.service.isOpen)
    }

    @Test
    fun aPresenceEventAfterStopOpensNothing() = runTest {
        var closedMode = true
        val fixture = fixture(listOf(realA3954()), closedMode = { closedMode }, installGate = true)

        fixture.connections.stop()
        fixture.coordinator.requestSessionSystemEvent(ADDRESS)
        runCurrent()
        fixture.connections.select(ADDRESS)
        runCurrent()

        assertTrue("a stopped service opens nothing for presence or a new selection", fixture.bridges.created.isEmpty())
        assertFalse(fixture.connections.modularActive)
        assertFalse(fixture.service.isOpen)
    }

    @Test
    fun stoppingWhileAPresenceOpenWaitsForTheLegacyReleaseOpensNothing() = runTest {
        var closedMode = false
        val events = mutableListOf<String>()
        val releaseGate = CompletableDeferred<Unit>()
        val lateManager = mockk<DeviceConnectionManager>(relaxed = true)
        every { lateManager.sessionStatusFlow } returns MutableStateFlow(SessionConnectionState.Connected)
        every { lateManager.close() } answers { events += "legacy-close" }
        val fixture = fixture(
            devices = listOf(realA3954()),
            closedMode = { closedMode },
            discovery = RecordingDiscovery(onRequest = { events += "discover" }),
            connectDevice = {
                withContext(NonCancellable) { releaseGate.await() }
                lateManager
            },
            surfaces = events,
            installGate = true,
        )
        fixture.connections.select(ADDRESS)
        runCurrent()
        closedMode = true
        fixture.coordinator.requestSessionSystemEvent(ADDRESS)
        runCurrent()

        val stop = backgroundScope.async { fixture.connections.stop() }
        runCurrent()
        releaseGate.complete(Unit)
        runCurrent()
        stop.await()

        assertTrue("legacy-close" in events)
        assertFalse("a stopped service takes no modular ownership", fixture.connections.modularActive)
        assertFalse("a stopped service releases no legacy surfaces", "released" in events)
        assertTrue("a stopped service opens nothing for the pending presence event", fixture.bridges.created.isEmpty())
    }

    @Test
    fun aNewSelectionWhileAPresenceOpenWaitsForTheLegacyReleaseReplacesIt() = runTest {
        var closedMode = false
        val events = mutableListOf<String>()
        val releaseGate = CompletableDeferred<Unit>()
        val lateManager = mockk<DeviceConnectionManager>(relaxed = true)
        every { lateManager.sessionStatusFlow } returns MutableStateFlow(SessionConnectionState.Connected)
        every { lateManager.close() } answers { events += "legacy-close" }
        val fixture = fixture(
            devices = listOf(realA3954(), realA3954(OTHER_ADDRESS)),
            closedMode = { closedMode },
            discovery = RecordingDiscovery(onRequest = { events += "discover" }),
            connectDevice = { mac ->
                events += "legacy-connect"
                if (mac == ADDRESS) {
                    withContext(NonCancellable) { releaseGate.await() }
                    lateManager
                } else {
                    newManager()
                }
            },
            surfaces = events,
            installGate = true,
        )
        fixture.connections.select(ADDRESS)
        runCurrent()
        closedMode = true
        fixture.coordinator.requestSessionSystemEvent(ADDRESS)
        runCurrent()
        assertTrue(fixture.bridges.created.isEmpty())

        fixture.connections.select(OTHER_ADDRESS)
        runCurrent()
        releaseGate.complete(Unit)
        runCurrent()

        assertTrue("legacy-close" in events)
        assertEquals("the new selection opens exactly one modular session", 1, fixture.bridges.created.size)
        assertEquals(
            "the superseded presence target is not opened; the new selection is",
            OTHER_ADDRESS.lowercase(),
            fixture.bridges.last().openRealTargets.single().macAddress,
        )
        assertEquals(listOf(ADDRESS), fixture.legacyAttempts)
        assertTrue(fixture.connections.modularActive)
    }

    @Test
    fun aPresenceOpenFollowedByTheServiceStartKeepsTheSystemOrigin() = runTest {
        var closedMode = false
        var autoConnect = true
        val events = mutableListOf<String>()
        val releaseGate = CompletableDeferred<Unit>()
        val lateManager = mockk<DeviceConnectionManager>(relaxed = true)
        every { lateManager.sessionStatusFlow } returns MutableStateFlow(SessionConnectionState.Connected)
        every { lateManager.close() } answers { events += "legacy-close" }
        val fixture = fixture(
            devices = listOf(realA3954()),
            closedMode = { closedMode },
            discovery = RecordingDiscovery(onRequest = { events += "discover" }),
            connectDevice = {
                withContext(NonCancellable) { releaseGate.await() }
                lateManager
            },
            surfaces = events,
            installGate = true,
            autoConnect = { autoConnect },
        )
        fixture.connections.select(ADDRESS)
        runCurrent()
        closedMode = true

        fixture.coordinator.requestSessionSystemEvent(ADDRESS)
        runCurrent()
        fixture.connections.select(ADDRESS, fromSystemEvent = true)
        runCurrent()
        assertTrue(fixture.bridges.created.isEmpty())

        autoConnect = false
        releaseGate.complete(Unit)
        runCurrent()

        assertTrue("legacy-close" in events)
        assertTrue(
            "the coalesced system request must re-check autoconnect after the release",
            fixture.bridges.created.isEmpty(),
        )
        assertFalse("a rejected system request takes no modular ownership", fixture.connections.modularActive)
        assertFalse("a rejected system request releases no legacy surfaces", "released" in events)
        assertFalse(fixture.service.isOpen)
    }

    @Test
    fun aServiceStartFollowedByAPresenceOpenKeepsTheSystemOrigin() = runTest {
        var closedMode = false
        var autoConnect = true
        val events = mutableListOf<String>()
        val releaseGate = CompletableDeferred<Unit>()
        val lateManager = mockk<DeviceConnectionManager>(relaxed = true)
        every { lateManager.sessionStatusFlow } returns MutableStateFlow(SessionConnectionState.Connected)
        every { lateManager.close() } answers { events += "legacy-close" }
        val fixture = fixture(
            devices = listOf(realA3954()),
            closedMode = { closedMode },
            discovery = RecordingDiscovery(onRequest = { events += "discover" }),
            connectDevice = {
                withContext(NonCancellable) { releaseGate.await() }
                lateManager
            },
            surfaces = events,
            installGate = true,
            autoConnect = { autoConnect },
        )
        fixture.connections.select(ADDRESS)
        runCurrent()
        closedMode = true

        fixture.connections.select(ADDRESS, fromSystemEvent = true)
        runCurrent()
        fixture.coordinator.requestSessionSystemEvent(ADDRESS)
        runCurrent()

        autoConnect = false
        releaseGate.complete(Unit)
        runCurrent()

        assertTrue("legacy-close" in events)
        assertTrue(
            "the presence request joining the pending system start must keep the system origin",
            fixture.bridges.created.isEmpty(),
        )
        assertFalse("a rejected system request takes no modular ownership", fixture.connections.modularActive)
        assertFalse("a rejected system request releases no legacy surfaces", "released" in events)
        assertFalse(fixture.service.isOpen)
    }

    @Test
    fun aManualSelectOfAPendingPresenceDeviceOpensWithAutoConnectOff() = runTest {
        var closedMode = false
        var autoConnect = true
        val events = mutableListOf<String>()
        val releaseGate = CompletableDeferred<Unit>()
        val lateManager = mockk<DeviceConnectionManager>(relaxed = true)
        every { lateManager.sessionStatusFlow } returns MutableStateFlow(SessionConnectionState.Connected)
        every { lateManager.close() } answers { events += "legacy-close" }
        val fixture = fixture(
            devices = listOf(realA3954()),
            closedMode = { closedMode },
            discovery = RecordingDiscovery(onRequest = { events += "discover" }),
            connectDevice = {
                withContext(NonCancellable) { releaseGate.await() }
                lateManager
            },
            surfaces = events,
            installGate = true,
            autoConnect = { autoConnect },
        )
        fixture.connections.select(ADDRESS)
        runCurrent()
        closedMode = true
        fixture.coordinator.requestSessionSystemEvent(ADDRESS)
        runCurrent()
        assertTrue(fixture.bridges.created.isEmpty())

        autoConnect = false
        fixture.connections.select(ADDRESS)
        runCurrent()
        releaseGate.complete(Unit)
        runCurrent()

        assertTrue("legacy-close" in events)
        assertEquals(
            "the manual selection of the pending device opens one modular session",
            1,
            fixture.bridges.created.size,
        )
        assertEquals(1, fixture.bridges.last().openRealCount)
        assertEquals(ADDRESS.lowercase(), fixture.bridges.last().openRealTargets.single().macAddress)
        assertTrue(fixture.connections.modularActive)
        assertTrue(fixture.service.isOpen)
    }

    @Test
    fun turningAutoConnectOffDuringTheServiceStartPathAbortsThePresenceOpen() = runTest {
        var closedMode = false
        var autoConnect = true
        val events = mutableListOf<String>()
        val releaseGate = CompletableDeferred<Unit>()
        val lateManager = mockk<DeviceConnectionManager>(relaxed = true)
        every { lateManager.sessionStatusFlow } returns MutableStateFlow(SessionConnectionState.Connected)
        every { lateManager.close() } answers { events += "legacy-close" }
        val fixture = fixture(
            devices = listOf(realA3954()),
            closedMode = { closedMode },
            discovery = RecordingDiscovery(onRequest = { events += "discover" }),
            connectDevice = { mac ->
                events += "legacy-connect"
                if (mac == ADDRESS) {
                    withContext(NonCancellable) { releaseGate.await() }
                    lateManager
                } else {
                    newManager()
                }
            },
            surfaces = events,
            installGate = true,
            autoConnect = { autoConnect },
        )
        val legacyCoordinator = AutoConnectCoordinator(
            isAutoConnectEnabled = { autoConnect },
            associatedAddresses = { listOf(ADDRESS) },
            savedDevices = { listOf(realA3954()) },
            connect = autoConnectDevice(
                startDeviceService = { mac -> fixture.connections.select(mac, fromSystemEvent = true) },
                requestPilotSession = fixture.coordinator::requestSessionSystemEvent,
            ),
        )

        legacyCoordinator.handleConnectedDevice(ADDRESS)
        runCurrent()
        closedMode = true

        // The real AutoConnectService path: the presence event requests the session and starts DeviceService.
        legacyCoordinator.handleConnectedDevice(ADDRESS)
        runCurrent()
        assertTrue(fixture.bridges.created.isEmpty())

        autoConnect = false
        releaseGate.complete(Unit)
        runCurrent()

        assertTrue("legacy-close" in events)
        assertTrue(
            "turning autoconnect off during the service-start release must not open a modular session",
            fixture.bridges.created.isEmpty(),
        )
        assertFalse("a rejected service start takes no modular ownership", fixture.connections.modularActive)
        assertFalse("a rejected service start releases no legacy surfaces", "released" in events)
        assertFalse(fixture.service.isOpen)
    }

    @Test
    fun aFailedReleaseAbortsTheSwitchToLegacyWithoutConnectingTheNewDevice() = runTest {
        var closedMode = true
        val failures = mutableListOf<Exception>()
        val legacy = mockk<DeviceConnectionController>(relaxed = true)
        coEvery { legacy.release() } throws IllegalStateException("the legacy socket could not be closed")
        val fixture = fixture(
            devices = listOf(realA3954(), realA3954(OTHER_ADDRESS)),
            closedMode = { closedMode },
            releaseFailures = failures,
            legacyOverride = legacy,
        )

        fixture.connections.select(ADDRESS)
        runCurrent()
        assertEquals("the failed release after a closed-mode selection is reported", 1, failures.size)
        assertTrue("no modular session opens after a failed legacy release", fixture.bridges.created.isEmpty())

        closedMode = false
        fixture.connections.select(OTHER_ADDRESS)
        runCurrent()

        assertEquals("the failed release is reported for the switch back too", 2, failures.size)
        verify(exactly = 0) { legacy.connect(any()) }
        assertTrue(fixture.bridges.created.isEmpty())
        assertFalse(fixture.connections.modularActive)
    }

    @Test
    fun aPresenceSubmittedDuringTheSurfaceHandoverDoesNotChangeTheSealedManualOrigin() = runTest {
        var closedMode = false
        var autoConnect = true
        val events = mutableListOf<String>()
        val releaseGate = CompletableDeferred<Unit>()
        val lateManager = mockk<DeviceConnectionManager>(relaxed = true)
        every { lateManager.sessionStatusFlow } returns MutableStateFlow(SessionConnectionState.Connected)
        every { lateManager.close() } answers { events += "legacy-close" }
        var surfaceSubmit: Boolean? = null
        lateinit var fixture: Fixture
        fixture = fixture(
            devices = listOf(realA3954()),
            closedMode = { closedMode },
            discovery = RecordingDiscovery(onRequest = { events += "discover" }),
            connectDevice = {
                withContext(NonCancellable) { releaseGate.await() }
                lateManager
            },
            surfaces = events,
            installGate = true,
            autoConnect = { autoConnect },
            onLegacySurfacesReleased = {
                if (surfaceSubmit == null) surfaceSubmit = fixture.connections.submitPresenceOpen(ADDRESS)
            },
        )
        fixture.connections.select(ADDRESS)
        runCurrent()
        closedMode = true
        fixture.connections.select(ADDRESS)
        runCurrent()
        assertTrue(fixture.bridges.created.isEmpty())

        autoConnect = false
        releaseGate.complete(Unit)
        runCurrent()

        assertEquals("the presence submitted during the handover is taken as its own request", true, surfaceSubmit)
        assertTrue("legacy-close" in events)
        assertEquals("the sealed manual request opens exactly one modular session", 1, fixture.bridges.created.size)
        assertEquals(1, fixture.bridges.last().openRealCount)
        assertEquals(ADDRESS.lowercase(), fixture.bridges.last().openRealTargets.single().macAddress)
        assertTrue(fixture.connections.modularActive)
        assertTrue(fixture.service.isOpen)
    }

    private class Fixture(
        val bridges: FakeModularSessions,
        val service: ModularDeviceService,
        val coordinator: AutoConnectCoordinator,
        val connections: DeviceServiceConnections,
        val legacyAttempts: MutableList<String>,
        val gate: LegacyConnectionGate,
    )

    private fun TestScope.fixture(
        devices: List<PairedDevice>,
        closedMode: () -> Boolean,
        discovery: RfcommServiceDiscoverySource = RecordingDiscovery(),
        connectDevice: (suspend (String) -> DeviceConnectionManager)? = null,
        coordinatorScope: CoroutineScope = backgroundScope,
        surfaces: MutableList<String>? = null,
        installGate: Boolean = false,
        autoConnect: () -> Boolean = { true },
        releaseFailures: MutableList<Exception>? = null,
        legacyOverride: DeviceConnectionController? = null,
        onLegacySurfacesReleased: (suspend () -> Unit)? = null,
    ): Fixture {
        val bridges = FakeModularSessions()
        val service = ModularDeviceService(
            StandardTestDispatcher(testScheduler),
            bridges,
            { mockk<AndroidRfcommConnector>(relaxed = true) },
        )
        val gate = LegacyConnectionGate()
        val coordinator = AutoConnectCoordinator(
            isAutoConnectEnabled = autoConnect,
            session = service,
            scope = coordinatorScope,
            targetResolver = ModularTargetResolver({ devices }, discovery),
            closedMode = closedMode,
            submitPresenceOpen = { macAddress -> gate.submitPresenceOpen(macAddress) },
        )
        val attempts = mutableListOf<String>()
        val legacy = legacyOverride ?: DeviceConnectionController(
            scope = backgroundScope,
            connectDevice = { mac ->
                attempts += mac
                (connectDevice ?: { newManager() })(mac)
            },
            onConnectionFailure = {},
        )
        val connections = DeviceServiceConnections(
            legacy = legacy,
            modular = coordinator,
            isClosedMode = closedMode,
            scope = backgroundScope,
            onLegacySurfacesReleased = {
                surfaces?.add("released")
                onLegacySurfacesReleased?.invoke()
            },
            onLegacySurfacesAcquired = { surfaces?.add("acquired") },
            onLegacyReleaseFailure = { failure -> releaseFailures?.add(failure) },
        )
        if (installGate) {
            gate.install(Any()) { macAddress -> connections.submitPresenceOpen(macAddress) }
        }
        return Fixture(bridges, service, coordinator, connections, attempts, gate)
    }

    private fun newManager(): DeviceConnectionManager = mockk<DeviceConnectionManager>(relaxed = true).also { manager ->
        every { manager.sessionStatusFlow } returns MutableStateFlow(SessionConnectionState.Connected)
    }

    private fun realA3954(address: String = ADDRESS) = PairedDevice(address, "SoundcoreA3954", false)

    private class RecordingDiscovery(
        private val onRequest: (String) -> Unit = {},
        private val result: (String) -> RfcommServiceDiscovery = {
            RfcommServiceDiscovery.Discovered(listOf(SERVICE_UUID))
        },
    ) : RfcommServiceDiscoverySource {
        val requested = mutableListOf<String>()

        override suspend fun serviceUuids(macAddress: String): RfcommServiceDiscovery {
            requested += macAddress
            onRequest(macAddress)
            return result(macAddress)
        }
    }

    private fun TestScope.settle(dispatcher: ManualDispatcher) {
        runCurrent()
        while (dispatcher.pending() > 0) {
            dispatcher.runAll()
            runCurrent()
        }
    }

    /** A dispatcher whose queued continuations run only when the test asks, to fix an awaited order. */
    private class ManualDispatcher : CoroutineDispatcher() {
        private val queued = ArrayDeque<Runnable>()

        override fun dispatch(context: CoroutineContext, block: Runnable) {
            queued.addLast(block)
        }

        fun pending(): Int = queued.size

        fun runAll() {
            while (queued.isNotEmpty()) {
                queued.removeFirst().run()
            }
        }
    }

    private companion object {
        const val ADDRESS = "AA:BB:CC:DD:EE:FF"
        const val OTHER_ADDRESS = "AA:BB:CC:DD:EE:11"
        const val THIRD_ADDRESS = "AA:BB:CC:DD:EE:22"

        val SERVICE_UUID: UUID = UUID.fromString("0cf12d31-fac3-4553-bd80-d6832e7d1202")
        val WINDOW = 30.seconds
        val ACCESS_DENIED = ModularSessionFailure.Transport(
            ModularIoStage.CONNECT,
            ModularTransportFailure.ACCESS_DENIED,
        )
    }
}
