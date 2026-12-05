package com.oppzippy.openscq30.features.autoconnect

import com.oppzippy.openscq30.features.modular.FakeModularSessions
import com.oppzippy.openscq30.features.modular.ModularDeviceService
import com.oppzippy.openscq30.features.modular.savedA3954Address
import com.oppzippy.openscq30.lib.bindings.ModularConnection
import com.oppzippy.openscq30.lib.bindings.ModularIoStage
import com.oppzippy.openscq30.lib.bindings.ModularSessionFailure
import com.oppzippy.openscq30.lib.bindings.ModularTransportFailure
import com.oppzippy.openscq30.lib.wrapper.PairedDevice
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.withContext
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class AutoConnectSystemEventRoutingTest {
    @Test
    fun anAllowedAclEventOnlyReopensTheSelectedPilotProfile() = runTest {
        val bridges = FakeModularSessions()
        val pilot = selectedPilotAfterLoss(bridges)
        val startedLegacy = mutableListOf<String>()
        val legacy = legacyCoordinator(pilot) { startedLegacy += it }

        legacy.handleConnectedDevice(OTHER_ADDRESS)
        runCurrent()
        assertEquals(1, bridges.created.size)

        legacy.handleConnectedDevice(ADDRESS.lowercase())
        runCurrent()

        assertEquals(listOf(OTHER_ADDRESS, ADDRESS.lowercase()), startedLegacy)
        assertEquals(2, bridges.created.size)
    }

    @Test
    fun thePresenceReconcileCanReopenTheSelectedPilotProfile() = runTest {
        val bridges = FakeModularSessions()
        val pilot = selectedPilotAfterLoss(bridges)
        val legacy = legacyCoordinator(pilot) {}

        // Presence can start the service after the ACL broadcast has already been sent.
        legacy.reconcileConnectedDevices(listOf(ADDRESS))
        runCurrent()

        assertEquals(2, bridges.created.size)
    }

    @Test
    fun aSavedA3954DoesNotStartThePilotBeforeTheUserOpensIt() = runTest {
        val bridges = FakeModularSessions()
        val pilot = pilotCoordinator(bridges)
        val legacy = legacyCoordinator(pilot) {}

        legacy.handleConnectedDevice(ADDRESS)
        runCurrent()

        assertTrue(bridges.created.isEmpty())
    }

    @Test
    fun anOsEventQueuedBeforeTheToggleWasDisabledCannotReopenThePilot() = runTest {
        var enabled = true
        val bridges = FakeModularSessions()
        val pilot = selectedPilotAfterLoss(bridges) { enabled }

        pilot.requestSessionSystemEvent(ADDRESS)
        enabled = false
        runCurrent()

        assertEquals(1, bridges.created.size)
        assertTrue(pilot.sessionView.value.connection is ModularConnection.Failed)

        pilot.requestSessionOpen()
        runCurrent()
        assertEquals(2, bridges.created.size)
    }

    @Test
    fun manualOpenAndExplicitDisconnectContinueWhileTheCatalogIsSuspended() = runTest {
        val bridges = FakeModularSessions()
        val service = ModularDeviceService(StandardTestDispatcher(testScheduler), bridges)
        var lookupStarted = false
        val pilot = AutoConnectCoordinator(
            isAutoConnectEnabled = { true },
            session = service,
            scope = backgroundScope,
            savedPilotAddress = {
                lookupStarted = true
                awaitCancellation()
            },
        )

        pilot.requestSessionOpen()
        runCurrent()
        assertTrue("the catalog lookup has started", lookupStarted)
        val openedWhileLookupWasPending = service.isOpen

        val close = backgroundScope.launch { pilot.disconnectSession() }
        runCurrent()
        assertTrue("explicit disconnect should not wait for the catalog", close.isCompleted)
        assertTrue("the virtual pilot should not wait for the catalog", openedWhileLookupWasPending)
        assertFalse(service.isOpen)
        assertEquals(ModularConnection.Closed, pilot.sessionView.value.connection)
    }

    @Test
    fun aLateCatalogResultCannotRebindThePilotAfterExplicitDisconnect() = runTest {
        val bridges = FakeModularSessions()
        val catalog = CompletableDeferred<String>()
        val pilot = AutoConnectCoordinator(
            isAutoConnectEnabled = { true },
            session = ModularDeviceService(StandardTestDispatcher(testScheduler), bridges),
            scope = backgroundScope,
            savedPilotAddress = { withContext(NonCancellable) { catalog.await() } },
        )

        pilot.requestSessionOpen()
        runCurrent()
        val close = backgroundScope.launch { pilot.disconnectSession() }
        runCurrent()
        val closedBeforeCatalogReturned = close.isCompleted

        catalog.complete(ADDRESS)
        runCurrent()
        pilot.requestSessionSystemEvent(ADDRESS)
        runCurrent()

        assertTrue(closedBeforeCatalogReturned)
        assertEquals(ModularConnection.Closed, pilot.sessionView.value.connection)
        assertEquals(1, bridges.created.size)
    }

    @Test
    fun aDemoOrAmbiguousSavedProfileCannotBindPhysicalEvents() {
        val a3954 = PairedDevice(ADDRESS, "SoundcoreA3954", false)
        val otherA3954 = PairedDevice(OTHER_ADDRESS, "SoundcoreA3954", false)

        assertNull(savedA3954Address(listOf(a3954.copy(isDemo = true))))
        assertNull(savedA3954Address(listOf(a3954, otherA3954)))
        assertEquals(ADDRESS, savedA3954Address(listOf(OTHER_DEVICE, a3954)))
    }

    private fun TestScope.selectedPilotAfterLoss(
        bridges: FakeModularSessions,
        autoConnect: () -> Boolean = { true },
    ): AutoConnectCoordinator {
        val pilot = pilotCoordinator(bridges, autoConnect)
        pilot.requestSessionOpen()
        runCurrent()
        bridges.last().emitReady()
        runCurrent()
        bridges.emitFailure(
            ModularSessionFailure.Transport(ModularIoStage.CONNECT, ModularTransportFailure.ACCESS_DENIED),
        )
        runCurrent()
        assertTrue(pilot.sessionView.value.connection is ModularConnection.Failed)
        assertEquals(1, bridges.last().closeCount)
        return pilot
    }

    private fun TestScope.pilotCoordinator(bridges: FakeModularSessions, autoConnect: () -> Boolean = { true }) =
        AutoConnectCoordinator(
            isAutoConnectEnabled = autoConnect,
            session = ModularDeviceService(StandardTestDispatcher(testScheduler), bridges),
            scope = backgroundScope,
            savedPilotAddress = { savedA3954Address(SAVED_DEVICES) },
        )

    private fun legacyCoordinator(pilot: AutoConnectCoordinator, startDeviceService: (String) -> Unit) =
        AutoConnectCoordinator(
            isAutoConnectEnabled = { true },
            associatedAddresses = { SAVED_DEVICES.map(PairedDevice::macAddress) },
            savedDevices = { SAVED_DEVICES },
            connect = autoConnectDevice(startDeviceService, pilot::requestSessionSystemEvent),
        )

    private companion object {
        const val ADDRESS = "AA:BB:CC:DD:EE:FF"
        const val OTHER_ADDRESS = "AA:BB:CC:DD:EE:11"
        val OTHER_DEVICE = PairedDevice(OTHER_ADDRESS, "SoundcoreA3949", false)
        val SAVED_DEVICES = listOf(OTHER_DEVICE, PairedDevice(ADDRESS, "SoundcoreA3954", false))
    }
}
