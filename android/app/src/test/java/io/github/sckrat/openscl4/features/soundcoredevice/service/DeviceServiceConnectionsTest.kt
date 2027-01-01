package io.github.sckrat.openscl4.features.soundcoredevice.service

import io.github.sckrat.openscl4.features.autoconnect.AutoConnectCoordinator
import io.github.sckrat.openscl4.features.autoconnect.AutoConnectEventRouter
import io.github.sckrat.openscl4.features.autoconnect.DisconnectOutcome
import io.github.sckrat.openscl4.features.modular.FakeModularSessions
import io.github.sckrat.openscl4.features.modular.ModularDeviceService
import io.github.sckrat.openscl4.features.phonelink.BluetoothAccess
import io.github.sckrat.openscl4.features.phonelink.FakePhoneLinkMonitor
import io.github.sckrat.openscl4.features.phonelink.PhoneLinkSignals
import io.github.sckrat.openscl4.features.phonelink.canonicalMacAddress
import io.github.sckrat.openscl4.features.soundcoredevice.ModularTargetResolver
import io.github.sckrat.openscl4.features.soundcoredevice.RfcommServiceDiscovery
import io.github.sckrat.openscl4.features.soundcoredevice.RfcommServiceDiscoverySource
import io.github.sckrat.openscl4.lib.bindings.AndroidRfcommConnector
import io.github.sckrat.openscl4.lib.bindings.ModularConnection
import io.github.sckrat.openscl4.lib.bindings.ModularIoStage
import io.github.sckrat.openscl4.lib.bindings.ModularSessionFailure
import io.github.sckrat.openscl4.lib.bindings.ModularTransportFailure
import io.github.sckrat.openscl4.lib.wrapper.PairedDevice
import io.mockk.clearAllMocks
import io.mockk.every
import io.mockk.junit4.MockKRule
import io.mockk.mockk
import java.util.UUID
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/** Saved-device service starts and teardown through the coordinator and a counting session bridge. */
@OptIn(ExperimentalCoroutinesApi::class)
class DeviceServiceConnectionsTest {
    @get:Rule
    val mockkRule = MockKRule(this)

    @After
    fun tearDown() {
        clearAllMocks()
    }

    @Test
    fun manualStartOpensTheSavedTargetThroughTheCoordinator() = runTest {
        val discovery = RecordingDiscovery()
        val fixture = fixture(listOf(realA3954()), discovery = discovery)

        fixture.connections.select(ADDRESS)
        runCurrent()

        assertEquals(1, fixture.bridges.created.size)
        assertEquals(1, fixture.bridges.last().openRealCount)
        assertEquals(0, fixture.bridges.last().openDemoCount)
        assertEquals(ADDRESS.lowercase(), fixture.bridges.last().openRealTargets.single().macAddress)
        assertTrue(fixture.service.isOpen)
    }

    @Test
    fun aFreshWidgetProjectionOpensExactlyItsSavedTarget() = runTest {
        val fixture = fixture(listOf(realA3954()))
        // The constructor's sequence zero is only the baseline; let the service
        // collector publish the actual disconnected revision before drawing it.
        runCurrent()
        val disconnectedSequence = fixture.coordinator.sessionState.value.sequence
        assertTrue(disconnectedSequence > 0L)
        assertEquals(ModularConnection.Closed, fixture.coordinator.sessionView.value.connection)
        fixture.connections.select(ADDRESS, widgetSequence = disconnectedSequence)
        runCurrent()
        assertEquals(1, fixture.bridges.created.size)
        assertEquals(ADDRESS.lowercase(), fixture.bridges.last().openRealTargets.single().macAddress)
        assertEquals(ADDRESS.lowercase(), fixture.connections.modularTargetAddress.value)
    }

    @Test
    fun aWidgetStartWhoseProjectionWasReplacedInTheCoordinatorQueueOpensNoSocketOfItsOwn() = runTest {
        val fixture = fixture(listOf(realA3954(), realA3954(OTHER_ADDRESS)))
        runCurrent()
        val disconnectedSequence = fixture.coordinator.sessionState.value.sequence
        assertTrue(disconnectedSequence > 0L)
        assertEquals(ModularConnection.Closed, fixture.coordinator.sessionView.value.connection)
        // Queue a genuine app selection first; when the widget's request reaches the
        // same coordinator the inactive sequence it was drawn from is no longer current.
        fixture.coordinator.requestSavedDeviceOpen(OTHER_ADDRESS)
        var refused = 0
        fixture.connections.select(ADDRESS, widgetSequence = disconnectedSequence) {
            refused++
            true
        }
        runCurrent()
        assertTrue(fixture.coordinator.sessionState.value.sequence > disconnectedSequence)
        assertEquals(1, refused)
        assertEquals(1, fixture.bridges.created.size)
        assertEquals(OTHER_ADDRESS.lowercase(), fixture.bridges.last().openRealTargets.single().macAddress)
        assertNull(fixture.connections.modularTargetAddress.value)
    }

    @Test
    fun anIgnoredLegacyStartCannotReplaceAPendingCurrentSelectionAndItsRefusalStopsLatestId() = runTest {
        val replies = mutableListOf<(Boolean) -> Boolean>()
        val coordinator = mockk<AutoConnectCoordinator> {
            every { requestServiceStart(any(), any(), null, null, any()) } answers {
                replies += lastArg<(Boolean) -> Boolean>()
            }
        }
        val connections = DeviceServiceConnections(coordinator, backgroundScope)
        connections.select(ADDRESS) { error("the previous start ID has been replaced") }
        runCurrent()
        var stops = 0
        connections.ignoreStart {
            stops++
            true
        }
        assertEquals(1, replies.size)
        assertEquals(0, stops)
        assertFalse(replies.single()(false))
        runCurrent()
        assertEquals(1, stops)
        assertNull(connections.modularTargetAddress.value)
    }

    @Test
    fun theOwnedModularTargetAddressFollowsOwnershipAndIsClearedOnStop() = runTest {
        val fixture = fixture(listOf(realA3954()))
        assertNull(fixture.connections.modularTargetAddress.value)

        fixture.connections.select(ADDRESS)
        runCurrent()

        assertEquals(ADDRESS.lowercase(), fixture.connections.modularTargetAddress.value)
        fixture.connections.stop()
        runCurrent()
        assertNull(fixture.connections.modularTargetAddress.value)
    }

    @Test
    fun coldPresenceStartsTheServiceAndClosesExactlyOnce() = runTest {
        val fixture = fixture(listOf(realA3954()))
        val started = mutableListOf<String>()
        val router = AutoConnectEventRouter(
            isAutoConnectEnabled = { true },
            associatedAddresses = { listOf(ADDRESS) },
            savedDevices = { listOf(realA3954()) },
            observationSequence = { fixture.coordinator.sessionState.value.sequence },
            connect = { address, _ -> started.add(address) },
        )
        router.reconcileConnectedDevices(listOf(ADDRESS))
        router.handleConnectedProfile(ADDRESS)
        runCurrent()
        assertEquals(1, started.size)
        assertTrue("routing an event by itself opens no socket", fixture.bridges.created.isEmpty())

        fixture.connections.select(started.single(), fromSystemEvent = true)
        runCurrent()
        val bridge = fixture.bridges.last()
        bridge.emitReady()
        runCurrent()
        fixture.connections.select(ADDRESS, fromSystemEvent = true)
        runCurrent()
        assertEquals(ADDRESS.lowercase(), fixture.connections.modularTargetAddress.value)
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
        val fixture = fixture(listOf(realA3954()))
        fixture.connections.select(ADDRESS)
        runCurrent()
        val bridge = fixture.bridges.last()
        bridge.emitReady()
        runCurrent()
        assertEquals(1, bridge.subscribeCount)
        assertTrue(fixture.coordinator.sessionView.value.connection is ModularConnection.Ready)

        fixture.connections.stop()
        runCurrent()

        assertFalse(fixture.service.isOpen)
        assertEquals(ModularConnection.Closed, fixture.coordinator.sessionView.value.connection)
        assertEquals(1, bridge.closeCount)
        assertEquals(0, bridge.activeRegistrations)
        assertEquals(1, bridge.registrationUnsubscribes)
        assertTrue(bridge.destroyed)

        // A second call is a no-op and touches nothing again.
        fixture.connections.stop()
        assertEquals(1, bridge.closeCount)
    }

    @Test
    fun aManualStartReopensTheSessionAfterASurfaceStopKeepsTheBoundServiceAlive() = runTest {
        val fixture = fixture(listOf(realA3954()))
        fixture.connections.select(ADDRESS)
        runCurrent()
        val original = fixture.bridges.last()
        original.emitReady()
        runCurrent()
        val state = fixture.coordinator.sessionState.value
        val selection = requireNotNull(fixture.connections.modularSelectionForSurfaceDisconnect())
        assertEquals(
            DisconnectOutcome.DISCONNECTED,
            fixture.coordinator.disconnectSession(state.sessionToken, state.sequence),
        )
        assertTrue(
            fixture.connections.stopAfterSurfaceDisconnect(selection, fixture.coordinator.sessionState.value.sequence) {
                true
            },
        )
        assertEquals(ModularConnection.Closed, fixture.coordinator.sessionView.value.connection)
        assertEquals(1, original.closeCount)

        // stopSelfResult removed the started state, but a client is still bound. Android delivers
        // the next manual onStartCommand to the same instance and does not call onCreate again.
        fixture.connections.select(ADDRESS)
        runCurrent()

        assertEquals("the next manual start opens a new control session", 2, fixture.bridges.created.size)
        val reopened = fixture.bridges.last()
        reopened.emitReady()
        runCurrent()
        assertTrue(fixture.coordinator.sessionView.value.connection is ModularConnection.Ready)
        assertEquals(0, original.activeRegistrations)
        assertEquals(1, reopened.activeRegistrations)
    }

    @Test
    fun aProfileReconciliationStartedBeforeDisconnectCannotReopenTheBoundService() = runTest {
        val linked = PhoneLinkSignals(BluetoothAccess.Ready, profileAddresses = setOf(canonicalMacAddress(ADDRESS)))
        val fixture =
            fixture(listOf(realA3954(), realA3954(OTHER_ADDRESS)), phoneLinkMonitor = FakePhoneLinkMonitor(linked))
        fixture.connections.select(ADDRESS)
        runCurrent()
        fixture.bridges.last().emitReady()
        runCurrent()

        val catalogRead = CompletableDeferred<List<PairedDevice>>()
        val router = AutoConnectEventRouter(
            isAutoConnectEnabled = { true },
            associatedAddresses = { listOf(ADDRESS) },
            savedDevices = { catalogRead.await() },
            observationSequence = { fixture.coordinator.sessionState.value.sequence },
            connect = { address, observedAt ->
                fixture.connections.select(address, fromSystemEvent = true, systemObservation = observedAt)
            },
        )
        backgroundScope.launch { router.reconcileConnectedDevices(listOf(ADDRESS)) }
        runCurrent()

        val ready = fixture.coordinator.sessionState.value
        val selection = requireNotNull(fixture.connections.modularSelectionForSurfaceDisconnect())
        assertEquals(
            DisconnectOutcome.DISCONNECTED,
            fixture.coordinator.disconnectSession(ready.sessionToken, ready.sequence),
        )
        val closed = fixture.coordinator.sessionState.value
        assertTrue(fixture.connections.stopAfterSurfaceDisconnect(selection, closed.sequence) { true })

        catalogRead.complete(listOf(realA3954()))
        runCurrent()
        assertEquals("the old Bluetooth observation opens no session", 1, fixture.bridges.created.size)
        assertEquals(closed, fixture.coordinator.sessionState.value)

        fixture.connections.select(OTHER_ADDRESS, fromSystemEvent = true, systemObservation = ready.sequence)
        fixture.connections.select(ADDRESS, fromSystemEvent = true, systemObservation = ready.sequence)
        runCurrent()
        assertEquals(canonicalMacAddress(OTHER_ADDRESS), fixture.bridges.last().openRealTargets.single().macAddress)
        assertEquals(DisconnectOutcome.DISCONNECTED, fixture.coordinator.disconnectSession())

        router.handleConnectedDevice(ADDRESS)
        runCurrent()
        assertEquals("a new ACL event can still start a session", 3, fixture.bridges.created.size)
        assertEquals(canonicalMacAddress(ADDRESS), fixture.bridges.last().openRealTargets.single().macAddress)
    }

    @Test
    fun anOldSystemStartForTheClosingTargetCannotDisplaceAnotherPendingSystemTarget() = runTest {
        val fixture = fixture(listOf(realA3954(), realA3954(OTHER_ADDRESS)))
        fixture.connections.select(ADDRESS)
        runCurrent()
        fixture.bridges.last().emitReady()
        runCurrent()

        val ready = fixture.coordinator.sessionState.value
        backgroundScope.launch(start = CoroutineStart.UNDISPATCHED) {
            fixture.coordinator.disconnectSession(ready.sessionToken, ready.sequence)
        }
        // Disconnect is queued but the service still owns A and the coordinator still shows Ready.
        assertEquals(ready, fixture.coordinator.sessionState.value)
        fixture.connections.select(OTHER_ADDRESS, fromSystemEvent = true, systemObservation = ready.sequence)
        fixture.connections.select(ADDRESS, fromSystemEvent = true, systemObservation = ready.sequence)
        runCurrent()

        assertEquals("the pending system start for B is preserved", 2, fixture.bridges.created.size)
        assertEquals(canonicalMacAddress(OTHER_ADDRESS), fixture.bridges.last().openRealTargets.single().macAddress)
    }

    @Test
    fun aFreshProfileForTheClosedTargetSupersedesAPendingSystemStartBlockedByAudio() = runTest {
        val linked = PhoneLinkSignals(
            BluetoothAccess.Ready,
            profileAddresses = setOf(canonicalMacAddress(ADDRESS)),
            audioDisconnectedAddresses = setOf(canonicalMacAddress(OTHER_ADDRESS)),
        )
        val fixture =
            fixture(listOf(realA3954(), realA3954(OTHER_ADDRESS)), phoneLinkMonitor = FakePhoneLinkMonitor(linked))
        fixture.connections.select(ADDRESS)
        runCurrent()
        fixture.bridges.last().emitReady()
        runCurrent()

        assertEquals(DisconnectOutcome.DISCONNECTED, fixture.coordinator.disconnectSession())
        val closed = fixture.coordinator.sessionState.value
        assertEquals(ModularConnection.Closed, fixture.coordinator.sessionView.value.connection)
        // The surface stop has not arrived yet, so the bound service still reports its old owner.
        assertEquals(canonicalMacAddress(ADDRESS), fixture.connections.modularTargetAddress.value)
        fixture.connections.select(OTHER_ADDRESS, fromSystemEvent = true, systemObservation = closed.sequence)
        fixture.connections.select(ADDRESS, fromSystemEvent = true, systemObservation = closed.sequence)
        runCurrent()

        assertEquals("the fresh observation starts a new session", 2, fixture.bridges.created.size)
        assertEquals(canonicalMacAddress(ADDRESS), fixture.bridges.last().openRealTargets.single().macAddress)
    }

    @Test
    fun aFreshProfileCanStartAfterThePreviousObservationWasRefusedInTheServiceQueue() = runTest {
        val fixture = fixture(listOf(realA3954()))
        fixture.connections.select(ADDRESS)
        runCurrent()
        fixture.bridges.last().emitReady()
        runCurrent()
        val ready = fixture.coordinator.sessionState.value
        var delivered = 0
        val router = AutoConnectEventRouter(
            isAutoConnectEnabled = { true },
            associatedAddresses = { listOf(ADDRESS) },
            savedDevices = { listOf(realA3954()) },
            observationSequence = { fixture.coordinator.sessionState.value.sequence },
            isObservationBlocked = fixture.coordinator::systemOpenBlocked,
            connect = { address, observedAt ->
                delivered++
                fixture.connections.select(address, fromSystemEvent = true, systemObservation = observedAt)
            },
        )

        backgroundScope.launch(start = CoroutineStart.UNDISPATCHED) {
            fixture.coordinator.disconnectSession(ready.sessionToken, ready.sequence)
        }
        router.handleConnectedProfile(ADDRESS)
        runCurrent()
        assertEquals(1, delivered)
        assertEquals(ModularConnection.Closed, fixture.coordinator.sessionView.value.connection)

        router.handleConnectedProfile(ADDRESS)
        runCurrent()
        assertEquals("a fresh profile observation can start control", 2, fixture.bridges.created.size)
        router.handleConnectedProfile(ADDRESS)
        runCurrent()
        assertEquals("the second audio profile does not start another service", 2, delivered)
    }

    @Test
    fun aDelayedSurfaceStopCannotCancelANewerServiceSelectionBeforeItReachesTheCoordinator() = runTest {
        val fixture = fixture(listOf(realA3954(), realA3954(OTHER_ADDRESS)))
        fixture.connections.select(ADDRESS)
        runCurrent()
        fixture.bridges.last().emitReady()
        runCurrent()
        val serviceSelection = requireNotNull(fixture.connections.modularSelectionForSurfaceDisconnect())
        fixture.coordinator.disconnectSession()
        val closedSequence = fixture.coordinator.sessionState.value.sequence
        assertEquals(ModularConnection.Closed, fixture.coordinator.sessionView.value.connection)

        // Android has already delivered the new start, but the coordinator has yet to see it.
        fixture.connections.select(OTHER_ADDRESS)
        assertEquals(closedSequence, fixture.coordinator.sessionState.value.sequence)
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
        assertEquals(OTHER_ADDRESS.lowercase(), fixture.connections.modularTargetAddress.value)
        assertTrue(fixture.coordinator.sessionView.value.connection is ModularConnection.Ready)
    }

    @Test
    fun theSurfaceStopRetriesAfterTheCoordinatorRefusesTheNewerStart() = runTest {
        val fixture = fixture(listOf(realA3954()), autoConnect = { false })
        fixture.connections.select(ADDRESS)
        runCurrent()
        fixture.bridges.last().emitReady()
        runCurrent()
        val serviceSelection = requireNotNull(fixture.connections.modularSelectionForSurfaceDisconnect())
        fixture.coordinator.disconnectSession()
        val closedSequence = fixture.coordinator.sessionState.value.sequence

        // Android already knows about the newer start ID before delivering it to the service.
        var startDelivered = false
        var stopAttempts = 0
        assertFalse(
            fixture.connections.stopAfterSurfaceDisconnect(serviceSelection, closedSequence) {
                stopAttempts++
                startDelivered
            },
        )
        assertEquals(1, stopAttempts)
        assertEquals(serviceSelection, fixture.connections.modularSelectionForSurfaceDisconnect())

        startDelivered = true
        fixture.connections.select(ADDRESS, fromSystemEvent = true)
        runCurrent()

        assertEquals(2, stopAttempts)
        fixture.connections.stop()
        runCurrent()

        assertNull(fixture.connections.modularSelectionForSurfaceDisconnect())
        assertNull(fixture.connections.modularTargetAddress.value)
        assertEquals(closedSequence, fixture.coordinator.sessionState.value.sequence)
        assertEquals(1, fixture.bridges.last().closeCount)
    }

    @Test
    fun aNewerAdmittedStartSupersedesTheDeferredSurfaceStop() = runTest {
        val fixture = fixture(listOf(realA3954(), realA3954(OTHER_ADDRESS)))
        fixture.connections.select(ADDRESS)
        runCurrent()
        fixture.bridges.last().emitReady()
        runCurrent()
        val previousSelection = requireNotNull(fixture.connections.modularSelectionForSurfaceDisconnect())
        fixture.coordinator.disconnectSession()
        val closedSequence = fixture.coordinator.sessionState.value.sequence

        var attempts = 0
        assertFalse(
            fixture.connections.stopAfterSurfaceDisconnect(previousSelection, closedSequence) {
                attempts++
                false
            },
        )
        fixture.connections.select(OTHER_ADDRESS, fromSystemEvent = true)
        runCurrent()
        fixture.bridges.last().emitReady()
        runCurrent()

        assertEquals(1, attempts)
        assertEquals(2, fixture.bridges.created.size)
        assertEquals(OTHER_ADDRESS.lowercase(), fixture.connections.modularTargetAddress.value)
        assertTrue(fixture.coordinator.sessionView.value.connection is ModularConnection.Ready)
    }

    @Test
    fun aRefusedManualStartDuringAudioLossRetriesTheDeferredSurfaceStop() = runTest {
        val address = canonicalMacAddress(ADDRESS)
        val linked = PhoneLinkSignals(BluetoothAccess.Ready, profileAddresses = setOf(address))
        val monitor = FakePhoneLinkMonitor(linked)
        val fixture = fixture(listOf(realA3954()), phoneLinkMonitor = monitor)
        fixture.connections.select(ADDRESS)
        runCurrent()
        fixture.bridges.last().emitReady()
        runCurrent()
        val previousSelection = requireNotNull(fixture.connections.modularSelectionForSurfaceDisconnect())
        monitor.signals.value = linked.copy(profileAddresses = emptySet(), audioDisconnectedAddresses = setOf(address))
        runCurrent()
        fixture.coordinator.disconnectSession()
        val closedSequence = fixture.coordinator.sessionState.value.sequence

        var attempts = 0
        assertFalse(
            fixture.connections.stopAfterSurfaceDisconnect(previousSelection, closedSequence) {
                attempts += 1
                attempts > 1
            },
        )
        fixture.connections.select(ADDRESS)
        assertEquals(previousSelection, fixture.connections.modularSelectionForSurfaceDisconnect())
        runCurrent()

        assertEquals(2, attempts)
        assertEquals(1, fixture.bridges.created.size)
        assertEquals(closedSequence, fixture.coordinator.sessionState.value.sequence)
        assertNull(fixture.connections.modularSelectionForSurfaceDisconnect())
    }

    @Test
    fun aPendingDuplicateSystemStartKeepsTheActiveSelectionAvailableForSurfaceDisconnect() = runTest {
        val serviceScope = CoroutineScope(backgroundScope.coroutineContext + UnconfinedTestDispatcher(testScheduler))
        val fixture = fixture(listOf(realA3954()), serviceScope = serviceScope)
        fixture.connections.select(ADDRESS)
        runCurrent()
        fixture.bridges.last().emitReady()
        runCurrent()
        val activeSelection = requireNotNull(fixture.connections.modularSelectionForSurfaceDisconnect())

        fixture.connections.select(ADDRESS, fromSystemEvent = true) {
            error("a refused duplicate must leave the active session to the Disconnect action")
        }
        val selectionFromSurface = fixture.connections.modularSelectionForSurfaceDisconnect()
        assertEquals(activeSelection, selectionFromSurface)
        fixture.coordinator.disconnectSession()
        val closedSequence = fixture.coordinator.sessionState.value.sequence

        assertEquals(1, fixture.bridges.created.size)
        assertTrue(fixture.connections.stopAfterSurfaceDisconnect(activeSelection, closedSequence) { true })
    }

    @Test
    fun aRefusedSystemStartDeliversTheSurfaceStopThatWaitedForItsDecision() = runTest {
        val fixture = fixture(listOf(realA3954()), autoConnect = { false })
        fixture.connections.select(ADDRESS)
        runCurrent()
        fixture.bridges.last().emitReady()
        runCurrent()
        val activeSelection = requireNotNull(fixture.connections.modularSelectionForSurfaceDisconnect())
        fixture.coordinator.disconnectSession()
        val closedSequence = fixture.coordinator.sessionState.value.sequence

        fixture.connections.select(ADDRESS, fromSystemEvent = true) {
            error("the pending surface Disconnect owns the stop")
        }
        val stops = mutableListOf<Long>()
        assertFalse(
            fixture.connections.stopAfterSurfaceDisconnect(activeSelection, closedSequence) {
                stops += closedSequence
                true
            },
        )
        assertTrue(stops.isEmpty())
        runCurrent()

        assertEquals(listOf(closedSequence), stops)
        assertNull(fixture.connections.modularSelectionForSurfaceDisconnect())
    }

    @Test
    fun stoppingWhileAnAttemptIsInFlightReleasesTheSessionAndItsSubscription() = runTest {
        val fixture = fixture(listOf(realA3954()))
        fixture.connections.select(ADDRESS)
        runCurrent()
        val bridge = fixture.bridges.last()
        assertTrue(fixture.service.isOpen)

        fixture.connections.stop()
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
    fun aRealSelectionThatCannotResolveOpensNoSocket() = runTest {
        val discovery = RecordingDiscovery(result = { RfcommServiceDiscovery.PermissionDenied })
        val fixture = fixture(listOf(realA3954()), discovery = discovery)

        fixture.connections.select(ADDRESS)
        runCurrent()

        val failed = fixture.coordinator.sessionView.value.connection as ModularConnection.Failed
        assertEquals(ACCESS_DENIED, failed.failure)
        assertEquals(null, failed.lastConfirmed)
        assertEquals(1, discovery.requested.size)
        assertTrue("a denied selection opens no socket", fixture.bridges.created.isEmpty())

        advanceTimeBy(WINDOW * 2)
        runCurrent()
        assertTrue(fixture.bridges.created.isEmpty())
    }

    @Test
    fun aRealOpenFailureRetriesTheSameRealTarget() = runTest {
        val fixture = fixture(listOf(realA3954()))
        fixture.bridges.failNextOpen(IllegalStateException("the socket could not be opened"))

        fixture.connections.select(ADDRESS)
        runCurrent()
        advanceTimeBy(WINDOW)
        runCurrent()

        assertTrue(fixture.coordinator.sessionView.value.connection is ModularConnection.Failed)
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
        )

        fixture.connections.select(ADDRESS)
        runCurrent()

        assertEquals(1, fixture.bridges.created.size)
        assertEquals(1, fixture.bridges.last().openDemoCount)
        assertEquals(0, fixture.bridges.last().openRealCount)
    }

    @Test
    fun aManualStartForThePendingSystemTargetWorksWithAutoConnectOff() = runTest {
        val fixture = fixture(listOf(realA3954()), autoConnect = { false })
        fixture.connections.select(ADDRESS, fromSystemEvent = true)
        fixture.connections.select(ADDRESS)
        runCurrent()

        assertEquals(1, fixture.bridges.last().openRealCount)
        assertEquals(1, fixture.bridges.created.size)
    }

    @Test
    fun aSystemStartThatIsDisabledBeforeDeliveryOpensNothing() = runTest {
        var enabled = true
        val fixture = fixture(listOf(realA3954()), autoConnect = { enabled })
        var stops = 0
        fixture.connections.select(ADDRESS, fromSystemEvent = true) {
            stops += 1
            true
        }
        enabled = false
        runCurrent()

        assertEquals(1, stops)
        assertTrue(fixture.bridges.created.isEmpty())
        assertNull(fixture.connections.modularTargetAddress.value)
    }

    @Test
    fun aRefusalQueuedForMainCannotStopANewerSelection() = runTest {
        val replies = mutableListOf<(Boolean) -> Boolean>()
        val coordinator = mockk<AutoConnectCoordinator> {
            every { requestServiceStart(any(), any(), null, null, any()) } answers {
                replies += lastArg<(Boolean) -> Boolean>()
            }
        }
        val connections = DeviceServiceConnections(coordinator, backgroundScope)
        connections.select(ADDRESS, fromSystemEvent = true) {
            error("the stale refusal must not stop the newer start")
        }
        runCurrent()
        assertFalse(replies.single()(false))

        connections.select(OTHER_ADDRESS)
        runCurrent()
        assertTrue(replies.last()(true))
        assertEquals(OTHER_ADDRESS.lowercase(), connections.modularTargetAddress.value)
    }

    @Test
    fun aNewSelectionReplacesThePendingSystemTargetBeforeOpeningASocket() = runTest {
        val fixture = fixture(listOf(realA3954(), realA3954(OTHER_ADDRESS)))
        fixture.connections.select(ADDRESS, fromSystemEvent = true)
        fixture.connections.select(OTHER_ADDRESS)
        runCurrent()

        assertEquals(1, fixture.bridges.created.size)
        assertEquals(OTHER_ADDRESS.lowercase(), fixture.bridges.last().openRealTargets.single().macAddress)
    }

    @Test
    fun stopDropsBothPendingAndLaterServiceStarts() = runTest {
        val fixture = fixture(listOf(realA3954()))
        fixture.connections.select(ADDRESS, fromSystemEvent = true)
        fixture.connections.stop()
        fixture.connections.select(ADDRESS)
        runCurrent()

        assertTrue(fixture.bridges.created.isEmpty())
        assertNull(fixture.connections.modularTargetAddress.value)
    }

    @Test
    fun aSystemStartAndItsRetryCannotOpenARecordThatNowNamesTheDemo() = runTest {
        val fixture = fixture(listOf(PairedDevice(ADDRESS, "SoundcoreA3954", true)))
        fixture.connections.select(ADDRESS, fromSystemEvent = true)
        runCurrent()

        assertTrue(fixture.bridges.created.isEmpty())
        assertTrue(fixture.coordinator.sessionView.value.connection is ModularConnection.Failed)

        fixture.coordinator.requestSessionOpen()
        runCurrent()

        assertTrue(fixture.bridges.created.isEmpty())
        assertTrue(fixture.coordinator.sessionView.value.connection is ModularConnection.Failed)
    }

    @Test
    fun aWidgetTapForTheSamePendingSystemTargetDoesNotRequireAutoConnect() = runTest {
        val fixture = fixture(listOf(realA3954()), autoConnect = { false })
        runCurrent()
        val sequence = fixture.coordinator.sessionState.value.sequence
        fixture.connections.select(ADDRESS, fromSystemEvent = true, systemObservation = sequence)
        fixture.connections.select(ADDRESS, widgetSequence = sequence)
        runCurrent()

        assertEquals(1, fixture.bridges.created.size)
        assertEquals(ADDRESS.lowercase(), fixture.bridges.last().openRealTargets.single().macAddress)
    }

    @Test
    fun aWidgetDeliveryCannotDisplaceAPendingAppSelection() = runTest {
        val fixture = fixture(listOf(realA3954(), realA3954(OTHER_ADDRESS)))
        runCurrent()
        val sequence = fixture.coordinator.sessionState.value.sequence
        fixture.connections.select(ADDRESS)
        fixture.connections.select(OTHER_ADDRESS, widgetSequence = sequence)
        runCurrent()

        assertEquals(1, fixture.bridges.created.size)
        assertEquals(ADDRESS.lowercase(), fixture.bridges.last().openRealTargets.single().macAddress)
    }

    @Test
    fun aSystemStartCannotReplaceAQueuedWidgetSelection() = runTest {
        checkWidgetPriority(systemFirst = false)
    }

    @Test
    fun aFreshWidgetSelectionSupersedesAPendingSystemStart() = runTest {
        checkWidgetPriority(systemFirst = true)
    }

    private fun TestScope.checkWidgetPriority(systemFirst: Boolean) {
        val serviceScope = CoroutineScope(backgroundScope.coroutineContext + UnconfinedTestDispatcher(testScheduler))
        val fixture = fixture(listOf(realA3954(), realA3954(OTHER_ADDRESS)), serviceScope = serviceScope)
        runCurrent()
        val sequence = fixture.coordinator.sessionState.value.sequence
        assertTrue(sequence > 0L)
        assertEquals(ModularConnection.Closed, fixture.coordinator.sessionView.value.connection)

        fun systemStart() = fixture.connections.select(
            OTHER_ADDRESS,
            fromSystemEvent = true,
            systemObservation = sequence,
        )

        if (systemFirst) systemStart()
        fixture.connections.select(ADDRESS, widgetSequence = sequence)
        if (!systemFirst) systemStart()
        runCurrent()

        assertEquals(1, fixture.bridges.created.size)
        assertEquals(ADDRESS.lowercase(), fixture.bridges.last().openRealTargets.single().macAddress)
        assertEquals(ADDRESS.lowercase(), fixture.connections.modularTargetAddress.value)
    }

    @Test
    fun aSystemStartCannotTakeOverAQueuedManualSelection() = runTest {
        val serviceScope = CoroutineScope(backgroundScope.coroutineContext + UnconfinedTestDispatcher(testScheduler))
        val fixture = fixture(listOf(realA3954(), realA3954(OTHER_ADDRESS)), serviceScope = serviceScope)
        fixture.connections.select(ADDRESS)
        fixture.connections.select(OTHER_ADDRESS, fromSystemEvent = true)
        runCurrent()

        assertEquals(1, fixture.bridges.created.size)
        assertEquals(ADDRESS.lowercase(), fixture.bridges.last().openRealTargets.single().macAddress)
        assertEquals(ADDRESS.lowercase(), fixture.connections.modularTargetAddress.value)
    }

    private class Fixture(
        val bridges: FakeModularSessions,
        val service: ModularDeviceService,
        val coordinator: AutoConnectCoordinator,
        val connections: DeviceServiceConnections,
    )

    private fun TestScope.fixture(
        devices: List<PairedDevice>,
        discovery: RfcommServiceDiscoverySource = RecordingDiscovery(),
        autoConnect: () -> Boolean = { true },
        serviceScope: CoroutineScope = backgroundScope,
        phoneLinkMonitor: FakePhoneLinkMonitor? = null,
    ): Fixture {
        val bridges = FakeModularSessions()
        val service = ModularDeviceService(
            StandardTestDispatcher(testScheduler),
            bridges,
            { mockk<AndroidRfcommConnector>(relaxed = true) },
        )
        val coordinator = AutoConnectCoordinator(
            isAutoConnectEnabled = autoConnect,
            session = service,
            scope = backgroundScope,
            targetResolver = ModularTargetResolver({ devices }, discovery),
            phoneLinkSignals = phoneLinkMonitor?.snapshot,
        )
        return Fixture(bridges, service, coordinator, DeviceServiceConnections(coordinator, serviceScope))
    }

    private fun realA3954(address: String = ADDRESS) = PairedDevice(address, "SoundcoreA3954", false)

    private class RecordingDiscovery(
        private val result: (String) -> RfcommServiceDiscovery = {
            RfcommServiceDiscovery.Discovered(listOf(SERVICE_UUID))
        },
    ) : RfcommServiceDiscoverySource {
        val requested = mutableListOf<String>()

        override suspend fun serviceUuids(macAddress: String): RfcommServiceDiscovery {
            requested += macAddress
            return result(macAddress)
        }
    }

    private companion object {
        const val ADDRESS = "AA:BB:CC:DD:EE:FF"
        const val OTHER_ADDRESS = "AA:BB:CC:DD:EE:11"

        val SERVICE_UUID: UUID = UUID.fromString("0cf12d31-fac3-4553-bd80-d6832e7d1202")
        val WINDOW = 30.seconds
        val ACCESS_DENIED = ModularSessionFailure.Transport(
            ModularIoStage.CONNECT,
            ModularTransportFailure.ACCESS_DENIED,
        )
    }
}
