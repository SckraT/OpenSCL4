package io.github.sckrat.openscl4.features.modular

import android.content.Context
import io.github.sckrat.openscl4.R
import io.github.sckrat.openscl4.features.soundcoredevice.ModularTargetResolution
import io.github.sckrat.openscl4.features.soundcoredevice.ModularTargetResolver
import io.github.sckrat.openscl4.features.soundcoredevice.RfcommServiceDiscovery
import io.github.sckrat.openscl4.features.soundcoredevice.RfcommServiceDiscoverySource
import io.github.sckrat.openscl4.lib.bindings.AndroidDatabaseMigrationException
import io.github.sckrat.openscl4.lib.bindings.ModularConnectionVariant
import io.github.sckrat.openscl4.lib.bindings.ModularDiscovery
import io.github.sckrat.openscl4.lib.bindings.ModularDiscoverySnapshot
import io.github.sckrat.openscl4.lib.bindings.ModularSavedDevices
import io.github.sckrat.openscl4.lib.bindings.listAndroidDatabaseCandidates
import io.github.sckrat.openscl4.lib.bindings.recoverAndroidDatabase
import io.github.sckrat.openscl4.lib.bindings.resolveAndroidDatabase
import io.github.sckrat.openscl4.lib.wrapper.ConnectionDescriptor
import io.github.sckrat.openscl4.lib.wrapper.PairedDevice
import io.mockk.every
import io.mockk.mockk
import java.io.File
import java.nio.file.Files
import java.util.UUID
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The saved-device catalog and add-device discovery seams of #492.
 *
 * Recovery uses the generated bindings and real temporary SQLite files. Other
 * checks use controlled fakes to verify missing or unsupported databases,
 * refusal handling and that no refusal substitutes a virtual device.
 */
class ModularSavedDevicesCatalogTest {
    private class FakeSavedDevicesBridge(val devices: MutableList<PairedDevice> = mutableListOf()) :
        SavedDevicesBridge {
        val calls = mutableListOf<String>()
        val initializeFailures = mutableListOf<SavedDevicesFailure>()

        override fun initialize() {
            calls += "initialize"
            if (initializeFailures.isNotEmpty()) {
                throw SavedDevicesCatalogException(initializeFailures.removeAt(0))
            }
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

    private class FakeDiscoveryBridge(
        var variants: List<DiscoveryVariant> = emptyList(),
        var failure: DiscoveryException? = null,
    ) : DiscoveryBridge {
        val requests = mutableListOf<DeviceDiscoveryRequest>()
        var cancels = 0

        override fun search(request: DeviceDiscoveryRequest): List<DiscoveryVariant> {
            requests += request
            failure?.let { throw it }
            return variants
        }

        override fun cancel() {
            cancels++
        }
    }

    @Test
    fun catalog_refuses_ambiguous_database_and_retries_after_explicit_recovery() = runTest {
        val root = Files.createTempDirectory("saved-database").toFile()
        try {
            val legacy = File(root, "openscq30_lib.sqlite")
            val active = File(root, "openscl4.sqlite")
            ModularSavedDevices(legacy.path).use { it.add(PairedDevice(ADDRESS, "SoundcoreA3954", false)) }
            ModularSavedDevices(active.path).use { it.add(PairedDevice(ADDRESS, "SoundcoreD1202C", false)) }
            val catalog = ModularSavedDevicesCatalog(
                UniFfiSavedDevicesBridge { ModularSavedDevices(resolveAndroidDatabase(root.path).path) },
                Dispatchers.IO,
            )
            val refusal = runCatching { catalog.list() }.exceptionOrNull() as SavedDevicesCatalogException
            assertEquals(SavedDevicesFailure.DATABASE_AMBIGUOUS, refusal.failure)
            val beforeLegacy = legacy.readBytes().toList()
            val beforeActive = active.readBytes().toList()
            val candidates = listAndroidDatabaseCandidates(root.path)
            assertEquals(setOf(legacy.name, active.name), candidates.map { it.name }.toSet())
            assertTrue(candidates.all { it.devices == 1uL })
            val selected = recoverAndroidDatabase(root.path, candidates.single { it.name == legacy.name })
            assertEquals("openscl4-recovered.sqlite", File(selected.path).name)
            assertEquals(listOf(PairedDevice(ADDRESS, "SoundcoreA3954", false)), catalog.list())
            assertEquals(selected.path, resolveAndroidDatabase(root.path).path)
            assertEquals(beforeLegacy, legacy.readBytes().toList())
            assertEquals(beforeActive, active.readBytes().toList())
        } finally {
            root.deleteRecursively()
        }
    }

    @Test
    fun catalogOffersBothRestoredPublicationsAndKeepsTheChosenDevicesAfterRestart() = runTest {
        val root = Files.createTempDirectory("restored-databases").toFile()
        try {
            val active = File(resolveAndroidDatabase(root.path).path)
            val recovered = File(root, "openscl4-recovered.sqlite")
            active.copyTo(recovered)
            val expected = PairedDevice(ADDRESS, "SoundcoreD1202C", false)
            ModularSavedDevices(active.path).use { it.add(PairedDevice(ADDRESS, "SoundcoreA3954", false)) }
            ModularSavedDevices(recovered.path).use { it.add(expected) }
            val before = listOf(active, recovered).map { it.readBytes().toList() }
            fun catalog() = ModularSavedDevicesCatalog(
                UniFfiSavedDevicesBridge { ModularSavedDevices(resolveAndroidDatabase(root.path).path) },
                Dispatchers.IO,
            )

            val current = catalog()
            val refusal = runCatching { current.list() }.exceptionOrNull() as SavedDevicesCatalogException
            assertEquals(SavedDevicesFailure.DATABASE_AMBIGUOUS, refusal.failure)
            val candidates = listAndroidDatabaseCandidates(root.path)
            assertEquals(setOf(active.name, recovered.name), candidates.map { it.name }.toSet())
            recoverAndroidDatabase(root.path, candidates.single { it.name == recovered.name })
            assertEquals(listOf(expected), current.list())
            assertEquals(listOf(expected), catalog().list())
            assertEquals(before, listOf(active, recovered).map { it.readBytes().toList() })
        } finally {
            root.deleteRecursively()
        }
    }

    @Test
    fun damagedPublicationDuringRecoveryReportsInvalidInsteadOfAnEmptyChoice() = runTest {
        val root = Files.createTempDirectory("restored-databases").toFile()
        try {
            val active = File(resolveAndroidDatabase(root.path).path)
            val recovered = active.copyTo(File(root, "openscl4-recovered.sqlite"))
            val catalog = ModularSavedDevicesCatalog(
                UniFfiSavedDevicesBridge { ModularSavedDevices(resolveAndroidDatabase(root.path).path) },
                Dispatchers.IO,
            )
            val initial = runCatching { catalog.list() }.exceptionOrNull() as SavedDevicesCatalogException
            assertEquals(SavedDevicesFailure.DATABASE_AMBIGUOUS, initial.failure)
            active.writeText("interrupted restore")
            val before = listOf(active, recovered).map { it.readBytes().toList() }
            val failure = runCatching {
                listAndroidDatabaseCandidates(root.path)
            }.exceptionOrNull() as AndroidDatabaseMigrationException
            assertEquals(SavedDevicesFailure.DATABASE_INVALID, failure.toSavedDevicesFailure())
            val retry = runCatching { catalog.list() }.exceptionOrNull() as SavedDevicesCatalogException
            assertEquals(SavedDevicesFailure.DATABASE_INVALID, retry.failure)
            assertEquals(before, listOf(active, recovered).map { it.readBytes().toList() })
        } finally {
            root.deleteRecursively()
        }
    }

    @Test
    fun modularCatalogReadsAMissingDatabaseAsEmptyAndInitializesOnce() = runTest {
        val bridge = FakeSavedDevicesBridge().apply {
            initializeFailures += SavedDevicesFailure.MISSING_DATABASE
        }
        val catalog = ModularSavedDevicesCatalog(bridge, Dispatchers.Unconfined)

        assertEquals(emptyList<PairedDevice>(), catalog.list())
        assertEquals(emptyList<PairedDevice>(), catalog.list())

        assertEquals(listOf("initialize", "list", "list"), bridge.calls)
    }

    @Test
    fun modularCatalogPairsAndUnpairsThroughTheSharedStore() = runTest {
        val bridge = FakeSavedDevicesBridge()
        val catalog = ModularSavedDevicesCatalog(bridge, Dispatchers.Unconfined)
        val device = PairedDevice(ADDRESS, "SoundcoreA3954", false)

        catalog.pair(device)
        assertEquals(listOf(device), catalog.list())
        catalog.unpair(device.macAddress)
        assertTrue(catalog.list().isEmpty())

        val error = try {
            catalog.unpair(OTHER_ADDRESS)
            null
        } catch (ex: SavedDevicesCatalogException) {
            ex
        }
        assertEquals(SavedDevicesFailure.NOT_FOUND, error?.failure)
    }

    @Test
    fun unsupportedSchemaIsRefusedWithoutReadingOrWriting() = runTest {
        val bridge = FakeSavedDevicesBridge().apply {
            initializeFailures += SavedDevicesFailure.UNMIGRATED_SCHEMA
        }
        val catalog = ModularSavedDevicesCatalog(bridge, Dispatchers.Unconfined)

        val error = try {
            catalog.list()
            null
        } catch (ex: SavedDevicesCatalogException) {
            ex
        }
        assertEquals(SavedDevicesFailure.UNMIGRATED_SCHEMA, error?.failure)
        assertEquals(listOf("initialize"), bridge.calls)
    }

    @Test
    fun modularSelectionReturnsSharedVariantsAndNeverSubstitutesDemoOnRefusal() = runTest {
        val variant = DiscoveryVariant(
            address = ADDRESS,
            name = "Soundcore Liberty 4 Pro",
            serviceUuid = UUID.fromString("0cf12d31-fac3-4553-bd80-d6832e7b3954"),
            selectedModel = "SoundcoreA3954",
            ambiguousModels = emptyList(),
            isSuggested = true,
        )
        val bridge = FakeDiscoveryBridge(
            variants = listOf(
                variant,
                variant.copy(address = OTHER_ADDRESS, name = ""),
            ),
        )
        val demo = ConnectionDescriptor("Soundcore A3954", DEMO_ADDRESS)
        var demoLookups = 0
        val reportedFailures = mutableListOf<DiscoveryFailure>()
        val discovery = ModularDeviceSelectionDiscovery(
            bridge = bridge,
            demoDescriptor = { model ->
                demoLookups++
                if (model == "SoundcoreA3954") demo else null
            },
            unknownName = { "Unknown" },
            ioDispatcher = Dispatchers.Unconfined,
            onFailure = { reportedFailures += it },
        )

        val real = discovery.listDevices("SoundcoreA3954", isDemoMode = false)
        assertEquals(
            listOf(
                ConnectionDescriptor("Soundcore Liberty 4 Pro", ADDRESS),
                ConnectionDescriptor("Unknown", OTHER_ADDRESS),
            ),
            real,
        )
        assertEquals(listOf(DeviceDiscoveryRequest(null, "SoundcoreA3954")), bridge.requests)
        assertEquals("the real path must not consult the demo descriptor", 0, demoLookups)

        assertEquals(listOf(demo), discovery.listDevices("SoundcoreA3954", isDemoMode = true))
        assertTrue(discovery.listDevices("SoundcoreD1202C", isDemoMode = true).isEmpty())

        val failures = listOf(
            DiscoveryFailure.PERMISSION_DENIED,
            DiscoveryFailure.BLUETOOTH_DISABLED,
            DiscoveryFailure.UNAVAILABLE,
            DiscoveryFailure.EMPTY,
            DiscoveryFailure.CANCELLED,
            DiscoveryFailure.STALE,
            DiscoveryFailure.RUNTIME_UNAVAILABLE,
        )
        for (failure in failures) {
            bridge.failure = DiscoveryException(failure)
            assertTrue(
                failure.toString() + " refusal must not offer a virtual device",
                discovery.listDevices("SoundcoreA3954", isDemoMode = false).isEmpty(),
            )
        }
        assertEquals(failures, reportedFailures)
    }

    @Test
    fun catalogBackedResolverReResolvesTheCurrentServiceUuid() = runTest {
        val bridge = FakeSavedDevicesBridge(
            mutableListOf(PairedDevice(ADDRESS, "SoundcoreD1202C", false)),
        )
        val catalog = ModularSavedDevicesCatalog(bridge, Dispatchers.Unconfined)
        var reported = listOf(D1202C_SERVICE)
        val requested = mutableListOf<String>()
        val discovery = object : RfcommServiceDiscoverySource {
            override suspend fun serviceUuids(macAddress: String): RfcommServiceDiscovery {
                requested += macAddress
                return RfcommServiceDiscovery.Discovered(reported)
            }
        }
        val resolver = ModularTargetResolver(savedDevices = { catalog.list() }, discovery = discovery)

        val first = (resolver.resolve(ADDRESS) as ModularTargetResolution.Selected).target as
            ModularSessionTarget.Rfcomm
        assertEquals(D1202C_SERVICE, first.serviceUuid)

        reported = listOf(D1202_SERVICE)
        val refreshed = (resolver.refreshRfcommTarget(ADDRESS) as ModularTargetResolution.Selected).target as
            ModularSessionTarget.Rfcomm
        assertEquals(D1202_SERVICE, refreshed.serviceUuid)
        assertEquals(listOf(ADDRESS.lowercase(), ADDRESS.lowercase()), requested)

        bridge.devices.clear()
        assertTrue(resolver.resolve(ADDRESS) is ModularTargetResolution.Failed)
    }

    @Test
    fun unknownNameIsResolvedAtMappingTimeSoALocaleChangeAppliesWithoutRebuildingTheSingleton() = runTest {
        var localizedUnknown = "Unknown"
        val context = mockk<Context>(relaxed = true)
        every { context.getString(R.string.unknown) } answers { localizedUnknown }
        val variant = ModularConnectionVariant(
            address = ADDRESS,
            name = "",
            serviceUuid = UUID.fromString("0cf12d31-fac3-4553-bd80-d6832e7b3954"),
            selectedModel = "SoundcoreA3954",
            ambiguousModels = emptyList(),
            isSuggested = true,
        )
        val snapshot = mockk<ModularDiscoverySnapshot>()
        every { snapshot.variants() } returns listOf(variant)
        val discovery = mockk<ModularDiscovery>()
        every { discovery.search(any()) } returns snapshot
        every { discovery.validate(snapshot) } returns Unit
        val selection = ModularCatalogModule.provideDeviceSelectionDiscovery(
            context = context,
            discovery = discovery,
        )

        assertEquals(
            listOf(ConnectionDescriptor("Unknown", ADDRESS)),
            selection.listDevices("SoundcoreA3954", isDemoMode = false),
        )
        localizedUnknown = "Неизвестно"
        assertEquals(
            listOf(ConnectionDescriptor("Неизвестно", ADDRESS)),
            selection.listDevices("SoundcoreA3954", isDemoMode = false),
        )
    }

    private companion object {
        const val ADDRESS = "AA:BB:CC:DD:EE:01"
        const val OTHER_ADDRESS = "AA:BB:CC:DD:EE:02"
        const val DEMO_ADDRESS = "AA:BB:CC:DD:EE:00"
        val D1202_SERVICE: UUID = UUID.fromString("0cf12d31-fac3-4553-bd80-d6832e7d1202")
        val D1202C_SERVICE: UUID = UUID.fromString("0cf12d31-fac3-4553-bd80-d6832e71202c")
    }
}
