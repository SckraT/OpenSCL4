package com.oppzippy.openscq30.features.modular

import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import com.oppzippy.openscq30.features.soundcoredevice.ModularTargetResolver
import com.oppzippy.openscq30.features.soundcoredevice.RfcommServiceDiscovery
import com.oppzippy.openscq30.features.soundcoredevice.RfcommServiceDiscoverySource
import com.oppzippy.openscq30.lib.bindings.AndroidRfcommConnector
import com.oppzippy.openscq30.lib.bindings.AndroidRfcommLink
import com.oppzippy.openscq30.lib.bindings.ModularConnection
import com.oppzippy.openscq30.lib.bindings.ModularRfcommService
import com.oppzippy.openscq30.lib.bindings.ModularRfcommTarget
import com.oppzippy.openscq30.lib.bindings.OpenScq30Session
import com.oppzippy.openscq30.lib.wrapper.PairedDevice
import dagger.Lazy as DaggerLazy
import java.util.UUID
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The closed-mode coordinator consumes the shared saved-device catalog for its target
 * and re-resolves the current RFCOMM service on recovery.
 *
 * The catalog bridge and the Bluetooth service answer are scripted; the coordinator,
 * ModularDeviceService, target resolver and fake session bridges are the production
 * types. No legacy OpenScq30Session is created.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class ModularCatalogCoordinatorTest {
    private class CatalogBridge(val devices: MutableList<PairedDevice>) : SavedDevicesBridge {
        val calls = mutableListOf<String>()

        override fun initialize() {
            calls += "initialize"
        }

        override fun list(): List<PairedDevice> {
            calls += "list"
            return devices.toList()
        }

        override fun add(device: PairedDevice) {
            calls += "add"
            devices.removeAll { it.macAddress.equals(device.macAddress, ignoreCase = true) }
            devices += device
        }

        override fun remove(macAddress: String) {
            calls += "remove"
            if (devices.none { it.macAddress.equals(macAddress, ignoreCase = true) }) {
                throw SavedDevicesCatalogException(SavedDevicesFailure.NOT_FOUND)
            }
            devices.removeAll { it.macAddress.equals(macAddress, ignoreCase = true) }
        }
    }

    @Test
    fun recoveryResolvesTheCurrentSavedTargetAndServiceFromTheSharedCatalog() = runTest {
        val bridge = CatalogBridge(mutableListOf(PairedDevice(ADDRESS, "SoundcoreD1202C", false)))
        var legacyCalls = 0
        val legacySession = object : DaggerLazy<OpenScq30Session> {
            override fun get(): OpenScq30Session {
                legacyCalls++
                error("the legacy session must not be created")
            }
        }
        val catalog = DeviceCatalog(
            isModular = { true },
            modular = ModularSavedDevicesCatalog(bridge, StandardTestDispatcher(testScheduler)),
            legacy = LegacySavedDevicesCatalog(legacySession),
        )
        var reported = listOf(D1202C_SERVICE)
        val requested = mutableListOf<String>()
        val discovery = object : RfcommServiceDiscoverySource {
            override suspend fun serviceUuids(macAddress: String): RfcommServiceDiscovery {
                requested += macAddress
                return RfcommServiceDiscovery.Discovered(reported)
            }
        }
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
            targetResolver = ModularTargetResolver(savedDevices = { catalog.list() }, discovery = discovery),
            closedMode = { true },
        )

        coordinator.requestSavedDeviceOpen(ADDRESS)
        runCurrent()
        assertEquals(1, bridges.created.size)
        val first = bridges.last()
        assertEquals(1, first.openRealCount)
        assertEquals(0, first.openDemoCount)
        assertEquals(ADDRESS.lowercase(), first.openRealTargets.single().macAddress)
        assertEquals(D1202C_SERVICE, first.openRealTargets.single().serviceUuid)
        assertEquals(listOf(ADDRESS.lowercase()), requested)
        assertTrue("the target came from the shared catalog", bridge.calls.contains("list"))

        first.emitReady()
        runCurrent()
        assertTrue(coordinator.sessionView.value.connection is ModularConnection.Ready)

        reported = listOf(D1202_SERVICE)
        bridges.emitFailure()
        runCurrent()
        assertTrue(coordinator.sessionView.value.connection is ModularConnection.Reconnecting)
        assertEquals(2, bridges.created.size)
        val recovery = bridges.last()
        assertEquals(1, recovery.openRealCount)
        assertEquals(0, recovery.openDemoCount)
        assertEquals(ADDRESS.lowercase(), recovery.openRealTargets.single().macAddress)
        assertEquals(
            "recovery resolves the newly reported D1202 UUID instead of reusing D1202C",
            D1202_SERVICE,
            recovery.openRealTargets.single().serviceUuid,
        )
        assertEquals(listOf(ADDRESS.lowercase(), ADDRESS.lowercase()), requested)
        assertEquals(0, legacyCalls)

        recovery.emitReady()
        runCurrent()
        assertTrue(coordinator.sessionView.value.connection is ModularConnection.Ready)
    }

    private class FakeConnector : AndroidRfcommConnector {
        override suspend fun open(target: ModularRfcommTarget, link: AndroidRfcommLink): ModularRfcommService =
            error("the fake bridge does not open a platform socket")

        override suspend fun write(data: ByteArray) = error("the fake bridge does not write")

        override fun closeSocket() = Unit
    }

    private companion object {
        const val ADDRESS = "AA:BB:CC:DD:EE:01"
        val D1202_SERVICE: UUID = UUID.fromString("0cf12d31-fac3-4553-bd80-d6832e7d1202")
        val D1202C_SERVICE: UUID = UUID.fromString("0cf12d31-fac3-4553-bd80-d6832e71202c")
    }
}
