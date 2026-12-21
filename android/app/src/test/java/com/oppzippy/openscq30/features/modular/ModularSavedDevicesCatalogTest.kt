package com.oppzippy.openscq30.features.modular

import android.content.Context
import com.oppzippy.openscq30.R
import com.oppzippy.openscq30.features.preferences.Preferences
import com.oppzippy.openscq30.features.soundcoredevice.ModularTargetResolution
import com.oppzippy.openscq30.features.soundcoredevice.ModularTargetResolver
import com.oppzippy.openscq30.features.soundcoredevice.RfcommServiceDiscovery
import com.oppzippy.openscq30.features.soundcoredevice.RfcommServiceDiscoverySource
import com.oppzippy.openscq30.lib.bindings.ModularConnectionVariant
import com.oppzippy.openscq30.lib.bindings.ModularDiscovery
import com.oppzippy.openscq30.lib.bindings.ModularDiscoverySnapshot
import com.oppzippy.openscq30.lib.bindings.OpenScq30Session
import com.oppzippy.openscq30.lib.wrapper.ConnectionDescriptor
import com.oppzippy.openscq30.lib.wrapper.PairedDevice
import dagger.Lazy as DaggerLazy
import io.mockk.coEvery
import io.mockk.every
import io.mockk.mockk
import java.util.UUID
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The saved-device catalog and add-device discovery seams of #492.
 *
 * These JVM checks replace the UniFFI bridge with controlled fakes: they pin the
 * closed-mode branch, the missing/unsupported database behavior, the refusal
 * vocabulary and that no refusal substitutes a virtual demonstration device. The
 * real generated bindings are exercised by ModularCatalogEndToEndTest.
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

    private class CountingCatalog(private val devices: List<PairedDevice> = emptyList()) : SavedDevicesCatalog {
        val calls = mutableListOf<String>()

        override suspend fun list(): List<PairedDevice> {
            calls += "list"
            return devices
        }

        override suspend fun pair(device: PairedDevice) {
            calls += "pair"
        }

        override suspend fun unpair(macAddress: String) {
            calls += "unpair"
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

    private class ThrowingLazy : DaggerLazy<OpenScq30Session> {
        var calls = 0

        override fun get(): OpenScq30Session {
            calls++
            error("the legacy session must not be created")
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
    fun closedModeUsesOnlyTheModularCatalogAndNeverTheLegacySession() = runTest {
        val modular = CountingCatalog(listOf(PairedDevice(ADDRESS, "SoundcoreA3954", false)))
        val legacy = CountingCatalog(listOf(PairedDevice(OTHER_ADDRESS, "SoundcoreA3954", false)))
        val legacySession = ThrowingLazy()
        val catalog = DeviceCatalog(
            isModular = { true },
            modular = modular,
            legacy = LegacySavedDevicesCatalog(legacySession),
        )

        assertEquals(ADDRESS, catalog.list().single().macAddress)
        catalog.pair(PairedDevice(ADDRESS, "SoundcoreA3954", false))
        catalog.unpair(ADDRESS)

        assertEquals(listOf("list", "pair", "unpair"), modular.calls)
        assertTrue(legacy.calls.isEmpty())
        assertEquals(0, legacySession.calls)
    }

    @Test
    fun closedModeOffKeepsTheUnchangedLegacyPath() = runTest {
        val modular = CountingCatalog()
        val legacy = CountingCatalog(listOf(PairedDevice(OTHER_ADDRESS, "SoundcoreA3954", false)))
        val catalog = DeviceCatalog(
            isModular = { false },
            modular = modular,
            legacy = legacy,
        )

        assertEquals(OTHER_ADDRESS, catalog.list().single().macAddress)
        catalog.pair(PairedDevice(OTHER_ADDRESS, "SoundcoreA3954", false))
        catalog.unpair(OTHER_ADDRESS)

        assertEquals(listOf("list", "pair", "unpair"), legacy.calls)
        assertTrue(modular.calls.isEmpty())
    }

    @Test
    fun legacyCatalogReadsTheLegacySessionOnlyWhenCalled() = runTest {
        val device = PairedDevice(ADDRESS, "SoundcoreA3954", false)
        val session = mockk<OpenScq30Session>()
        coEvery { session.pairedDevices() } returns listOf(device)
        var created = 0
        val catalog = LegacySavedDevicesCatalog(
            DaggerLazy {
                created++
                session
            },
        )

        assertEquals(listOf(device), catalog.list())
        assertEquals(1, created)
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
    fun appDiscoveryUsesModularDiscoveryInClosedModeAndLegacyOnlyWhenOff() = runTest {
        val variant = DiscoveryVariant(
            address = ADDRESS,
            name = "Soundcore Liberty 4 Pro",
            serviceUuid = UUID.fromString("0cf12d31-fac3-4553-bd80-d6832e7b3954"),
            selectedModel = "SoundcoreA3954",
            ambiguousModels = emptyList(),
            isSuggested = true,
        )
        val session = mockk<OpenScq30Session>()
        coEvery { session.listDemoDevices(any()) } returns listOf(
            ConnectionDescriptor("Legacy Demo", DEMO_ADDRESS),
        )
        var modularMode = true
        var created = 0
        val discovery = AppDeviceSelectionDiscovery(
            isModular = { modularMode },
            modular = ModularDeviceSelectionDiscovery(
                bridge = FakeDiscoveryBridge(variants = listOf(variant)),
                demoDescriptor = { null },
                unknownName = { "Unknown" },
                ioDispatcher = Dispatchers.Unconfined,
            ),
            legacySession = DaggerLazy {
                created++
                session
            },
            application = mockk(relaxed = true),
        )
        val scope = CoroutineScope(Dispatchers.Unconfined)

        assertEquals(
            listOf(ConnectionDescriptor("Soundcore Liberty 4 Pro", ADDRESS)),
            discovery.listDevices("SoundcoreA3954", isDemoMode = false, scope = scope),
        )
        assertEquals(0, created)

        modularMode = false
        assertEquals(
            listOf(ConnectionDescriptor("Legacy Demo", DEMO_ADDRESS)),
            discovery.listDevices("SoundcoreA3954", isDemoMode = true, scope = scope),
        )
        assertEquals(1, created)
    }

    @Test
    fun catalogBackedResolverReResolvesTheCurrentServiceUuidWithoutTheLegacySession() = runTest {
        val bridge = FakeSavedDevicesBridge(
            mutableListOf(PairedDevice(ADDRESS, "SoundcoreD1202C", false)),
        )
        val legacySession = ThrowingLazy()
        val catalog = DeviceCatalog(
            isModular = { true },
            modular = ModularSavedDevicesCatalog(bridge, Dispatchers.Unconfined),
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
        val resolver = ModularTargetResolver(savedDevices = { catalog.list() }, discovery = discovery)

        val first = (resolver.resolve(ADDRESS) as ModularTargetResolution.Selected).target as
            ModularSessionTarget.Rfcomm
        assertEquals(D1202C_SERVICE, first.serviceUuid)

        reported = listOf(D1202_SERVICE)
        val refreshed = (resolver.refreshRfcommTarget(ADDRESS) as ModularTargetResolution.Selected).target as
            ModularSessionTarget.Rfcomm
        assertEquals(D1202_SERVICE, refreshed.serviceUuid)
        assertEquals(listOf(ADDRESS.lowercase(), ADDRESS.lowercase()), requested)
        assertEquals(0, legacySession.calls)

        bridge.devices.clear()
        assertTrue(resolver.resolve(ADDRESS) is ModularTargetResolution.Failed)
        assertEquals(0, legacySession.calls)
    }

    @Test
    fun unknownNameIsResolvedAtMappingTimeSoALocaleChangeAppliesWithoutRebuildingTheSingleton() = runTest {
        var localizedUnknown = "Unknown"
        val context = mockk<Context>(relaxed = true)
        every { context.getString(R.string.unknown) } answers { localizedUnknown }
        val preferences = mockk<Preferences>(relaxed = true)
        every { preferences.modularSession } returns true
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
            preferences = preferences,
            discovery = discovery,
            session = DaggerLazy { error("the legacy session must not be created") },
        )
        val scope = CoroutineScope(Dispatchers.Unconfined)

        assertEquals(
            listOf(ConnectionDescriptor("Unknown", ADDRESS)),
            selection.listDevices("SoundcoreA3954", isDemoMode = false, scope = scope),
        )
        localizedUnknown = "Неизвестно"
        assertEquals(
            listOf(ConnectionDescriptor("Неизвестно", ADDRESS)),
            selection.listDevices("SoundcoreA3954", isDemoMode = false, scope = scope),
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
