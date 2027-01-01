package io.github.sckrat.openscl4.features.modular

import io.github.sckrat.openscl4.features.migration.LegacyProfileFixture
import io.github.sckrat.openscl4.lib.bindings.ModularDiscoveredDevice
import io.github.sckrat.openscl4.lib.bindings.ModularDiscovery
import io.github.sckrat.openscl4.lib.bindings.ModularDiscoveryException
import io.github.sckrat.openscl4.lib.bindings.ModularDiscoverySource
import io.github.sckrat.openscl4.lib.bindings.ModularSavedDevices
import io.github.sckrat.openscl4.lib.bindings.modularDemoDescriptor
import io.github.sckrat.openscl4.lib.wrapper.ConnectionDescriptor
import io.github.sckrat.openscl4.lib.wrapper.PairedDevice
import java.io.File
import java.nio.file.Files
import java.util.UUID
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Real generated-UniFFI checks for the #492 saved-device catalog and discovery.
 *
 * The bridges, shared Rust storage/discovery, the generated Kotlin bindings and the
 * shared SQLite file are real; only the platform Bluetooth enumeration is scripted.
 * No socket, real device or virtual session is opened by these tests.
 */
class ModularCatalogEndToEndTest {
    private class FakeDiscoverySource(
        var devices: List<ModularDiscoveredDevice> = emptyList(),
        var failure: ModularDiscoveryException? = null,
    ) : ModularDiscoverySource {
        var discoveries = 0

        override suspend fun discover(): List<ModularDiscoveredDevice> {
            discoveries++
            failure?.let { throw it }
            return devices
        }
    }

    @Test(timeout = 60_000)
    fun savedDevicesCatalogSharesTheLegacyDatabaseThroughTheGeneratedBinding() = runBlocking {
        val directory = Files.createTempDirectory("openscl4-492-catalog-").toFile()
        val path = File(directory, "openscq30_lib.sqlite").path
        try {
            ModularSavedDevices(path).use { binding ->
                val catalog = ModularSavedDevicesCatalog(UniFfiSavedDevicesBridge(binding), Dispatchers.IO)
                assertTrue(catalog.list().isEmpty())
                assertFalse("a read must not create the database", File(path).exists())

                val fixture = LegacyProfileFixture.create(path)
                assertEquals(listOf(fixture.device), catalog.list())

                val saved = PairedDevice(ADDRESS_P31I, "SoundcoreD1202C", false)
                catalog.pair(saved)
                assertEquals(setOf(fixture.device, saved), catalog.list().toSet())
                catalog.unpair(fixture.device.macAddress)
            }

            // Reopening the database sees the updated records in the same file.
            ModularSavedDevices(path).use { binding ->
                val catalog = ModularSavedDevicesCatalog(UniFfiSavedDevicesBridge(binding), Dispatchers.IO)
                assertEquals(listOf(PairedDevice(ADDRESS_P31I, "SoundcoreD1202C", false)), catalog.list())
                catalog.unpair(ADDRESS_P31I)
                assertTrue(catalog.list().isEmpty())
            }
        } finally {
            directory.deleteRecursively()
        }
    }

    @Test(timeout = 60_000)
    fun modularDiscoveryMapsSharedVariantsAndRefusalsThroughTheGeneratedBinding() = runBlocking {
        val source = FakeDiscoverySource(
            devices = listOf(
                ModularDiscoveredDevice(ADDRESS_A3954, "Soundcore Liberty 4 Pro", listOf(VENDOR_A3954)),
                ModularDiscoveredDevice(ADDRESS_P31I, "soundcore P31i", listOf(D1202C_SERVICE)),
                ModularDiscoveredDevice(ADDRESS_R60I, "soundcore R60i NC", listOf(D1202_SERVICE)),
            ),
        )
        val discovery = ModularDiscovery(source)
        val bridge = UniFfiDiscoveryBridge(discovery)
        val reportedFailures = mutableListOf<DiscoveryFailure>()
        val selection = ModularDeviceSelectionDiscovery(
            bridge = bridge,
            demoDescriptor = { model -> modularDemoDescriptor(model) },
            unknownName = { "Unknown" },
            ioDispatcher = Dispatchers.IO,
            onFailure = { reportedFailures += it },
        )

        val variants = bridge.search(DeviceDiscoveryRequest(nameQuery = null, model = "SoundcoreA3954"))
        assertEquals(
            listOf(ADDRESS_A3954, ADDRESS_P31I, ADDRESS_R60I),
            variants.map { it.address },
        )
        val a3954 = variants.first { it.address.equals(ADDRESS_A3954, ignoreCase = true) }
        assertEquals("SoundcoreA3954", a3954.selectedModel)
        assertTrue("the requested model is suggested first", a3954.isSuggested)
        assertEquals(VENDOR_A3954, a3954.serviceUuid)
        val p31i = variants.first { it.address.equals(ADDRESS_P31I, ignoreCase = true) }
        assertEquals("SoundcoreD1202C", p31i.selectedModel)
        assertFalse(p31i.isSuggested)
        assertEquals(D1202C_SERVICE, p31i.serviceUuid)
        val r60i = variants.first { it.address.equals(ADDRESS_R60I, ignoreCase = true) }
        assertEquals("SoundcoreD1202", r60i.selectedModel)
        assertFalse(r60i.isSuggested)
        assertEquals(D1202_SERVICE, r60i.serviceUuid)

        val listed = selection.listDevices("SoundcoreA3954", isDemoMode = false)
        assertEquals(
            listOf(
                ConnectionDescriptor("Soundcore Liberty 4 Pro", ADDRESS_A3954),
                ConnectionDescriptor("soundcore P31i", ADDRESS_P31I),
                ConnectionDescriptor("soundcore R60i NC", ADDRESS_R60I),
            ),
            listed,
        )
        assertEquals(ADDRESS_R60I, listed.last().macAddress)

        val expectedDemo = requireNotNull(modularDemoDescriptor("SoundcoreA3954"))
        val demo = selection.listDevices("SoundcoreA3954", isDemoMode = true)
        assertEquals(listOf(expectedDemo), demo)
        assertTrue(listed.none { it.macAddress.equals(expectedDemo.macAddress, ignoreCase = true) })
        assertNull(modularDemoDescriptor("SoundcoreD1202C"))
        assertTrue(selection.listDevices("SoundcoreD1202C", isDemoMode = true).isEmpty())

        val before = source.discoveries
        source.failure = ModularDiscoveryException.PermissionDenied()
        assertTrue(selection.listDevices("SoundcoreA3954", isDemoMode = false).isEmpty())
        assertEquals(before + 1, source.discoveries)

        source.failure = null
        source.devices = emptyList()
        assertTrue(selection.listDevices("SoundcoreA3954", isDemoMode = false).isEmpty())
        assertEquals(
            listOf(DiscoveryFailure.PERMISSION_DENIED, DiscoveryFailure.EMPTY),
            reportedFailures,
        )
    }

    private companion object {
        const val ADDRESS_A3954 = "AA:BB:CC:DD:EE:01"
        const val ADDRESS_P31I = "AA:BB:CC:DD:EE:02"
        const val ADDRESS_R60I = "AA:BB:CC:DD:EE:03"
        val VENDOR_A3954: UUID = UUID.fromString("0cf12d31-fac3-4553-bd80-d6832e7b3954")
        val D1202_SERVICE: UUID = UUID.fromString("0cf12d31-fac3-4553-bd80-d6832e7d1202")
        val D1202C_SERVICE: UUID = UUID.fromString("0cf12d31-fac3-4553-bd80-d6832e71202c")
    }
}
