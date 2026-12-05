package com.oppzippy.openscq30.features.autoconnect

import com.oppzippy.openscq30.features.modular.FakeModularSessions
import com.oppzippy.openscq30.features.modular.ModularDeviceService
import com.oppzippy.openscq30.lib.wrapper.PairedDevice
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The OS-event routing of the two autoconnect faces.
 *
 * `AutoConnectService` still starts the legacy device service for an allowed event, and the same event must
 * reach the application-scoped modular queue: the ticket's system-event start is wired in production, not
 * only exercised by the coordinator tests. The hardware selection and the real transport remain #276.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class AutoConnectSystemEventRoutingTest {
    @Test
    fun anAllowedSystemEventFromTheLegacyPathReachesThePilotQueue() = runTest {
        val bridges = FakeModularSessions()
        val service = newService(bridges)
        val pilot = pilotCoordinator(service)
        val startedLegacy = mutableListOf<String>()
        val legacy = legacyCoordinator(
            connect = autoConnectDevice(
                startDeviceService = { startedLegacy += it },
                requestPilotSession = pilot::requestSessionSystemEvent,
            ),
        )

        legacy.handleConnectedDevice(ADDRESS)
        runCurrent()

        assertEquals("the legacy device service still starts", listOf(ADDRESS), startedLegacy)
        assertEquals("the allowed OS event reaches the modular queue", 1, bridges.created.size)
        assertTrue(service.isOpen)
    }

    @Test
    fun thePresenceReconcileReachesThePilotQueueToo() = runTest {
        val bridges = FakeModularSessions()
        val service = newService(bridges)
        val pilot = pilotCoordinator(service)
        val legacy = legacyCoordinator(
            connect = autoConnectDevice(
                startDeviceService = {},
                requestPilotSession = pilot::requestSessionSystemEvent,
            ),
        )

        // A companion-presence start has no new ACL broadcast: it reconciles the already connected device.
        legacy.reconcileConnectedDevices(listOf(ADDRESS))
        runCurrent()

        assertEquals(1, bridges.created.size)
        assertTrue(service.isOpen)
    }

    @Test
    fun aDisabledAutoconnectEventDoesNotReachThePilotQueue() = runTest {
        val bridges = FakeModularSessions()
        val service = newService(bridges)
        val pilot = pilotCoordinator(service)
        val legacy = legacyCoordinator(
            connect = autoConnectDevice(
                startDeviceService = {},
                requestPilotSession = pilot::requestSessionSystemEvent,
            ),
            autoConnect = false,
        )

        legacy.handleConnectedDevice(ADDRESS)
        runCurrent()

        assertTrue("the autoconnect toggle still gates OS-event starts", bridges.created.isEmpty())
    }

    private fun TestScope.newService(bridges: FakeModularSessions) =
        ModularDeviceService(StandardTestDispatcher(testScheduler), bridges)

    private fun TestScope.pilotCoordinator(service: ModularDeviceService) = AutoConnectCoordinator(
        isAutoConnectEnabled = { true },
        session = service,
        scope = backgroundScope,
    )

    /** The legacy autoconnect face of the coordinator, as `AutoConnectService` builds it. */
    private fun legacyCoordinator(connect: (String) -> Unit, autoConnect: Boolean = true) = AutoConnectCoordinator(
        isAutoConnectEnabled = { autoConnect },
        associatedAddresses = { listOf(ADDRESS) },
        savedDevices = { listOf(PairedDevice(ADDRESS, "model", false)) },
        connect = connect,
    )

    private companion object {
        const val ADDRESS = "AA:BB:CC:DD:EE:FF"
    }
}
