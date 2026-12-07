package com.oppzippy.openscq30.features.migration

import android.util.Log
import com.oppzippy.openscq30.features.modular.MigratedStoredQuickPresets
import com.oppzippy.openscq30.features.modular.ModularDeviceService
import com.oppzippy.openscq30.features.modular.ModularPilotMode
import com.oppzippy.openscq30.features.modular.ModularPilotWriteOutcome
import com.oppzippy.openscq30.features.modular.StoredQuickPresetNames
import com.oppzippy.openscq30.features.soundcoredevice.service.DeviceConnectionManager
import com.oppzippy.openscq30.features.statusnotification.storage.QuickPresetSlot
import com.oppzippy.openscq30.lib.bindings.AndroidRfcommConnectionBackend
import com.oppzippy.openscq30.lib.bindings.ManualConnectionBackends
import com.oppzippy.openscq30.lib.bindings.ManualRfcommConnectionBox
import com.oppzippy.openscq30.lib.bindings.ModularConnection
import com.oppzippy.openscq30.lib.bindings.ModularLegacyMigrationOutcome
import com.oppzippy.openscq30.lib.bindings.ModularServiceException
import com.oppzippy.openscq30.lib.bindings.RfcommServiceSelectionStrategy
import com.oppzippy.openscq30.lib.bindings.SettingIdValuePair
import com.oppzippy.openscq30.lib.bindings.migrateLegacyProfileStore
import com.oppzippy.openscq30.lib.bindings.newSession
import com.oppzippy.openscq30.lib.bindings.storedQuickPresetNames
import com.oppzippy.openscq30.lib.wrapper.ConnectionDescriptor
import com.oppzippy.openscq30.lib.wrapper.ModifiableSelectCommandInner
import com.oppzippy.openscq30.lib.wrapper.PairedDevice
import com.oppzippy.openscq30.lib.wrapper.Setting
import com.oppzippy.openscq30.lib.wrapper.Value
import com.oppzippy.openscq30.lib.wrapper.toValue
import io.mockk.every
import io.mockk.mockkStatic
import io.mockk.unmockkStatic
import java.io.File
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/**
 * End-to-end update scenario of the Android pilot on the virtual A3954.
 *
 * A 1.x test database (never user data) is created through the 1.x session API,
 * migrated through the exported UniFFI bridge, resolved by a Room quick-preset
 * slot and applied through the modular session. The 1.x source stays intact for
 * the saved devices and the manual profile import.
 */
class MigratedProfileStoreTest {
    @get:Rule
    val temporaryFolder = TemporaryFolder()

    private val unusedBackend = object : AndroidRfcommConnectionBackend {
        override suspend fun devices(): List<ConnectionDescriptor> = error("the demo device uses no Bluetooth backend")

        override suspend fun connect(
            macAddress: String,
            serviceSelectionStrategy: RfcommServiceSelectionStrategy,
            outputBox: ManualRfcommConnectionBox,
        ) = error("the demo device uses no Bluetooth backend")
    }

    @Before
    fun setUp() {
        mockkStatic(Log::class)
        every { Log.v(any(), any()) } returns 0
        every { Log.w(any(), any<String>(), any()) } returns 0
        every { Log.e(any(), any<String>(), any()) } returns 0
    }

    @After
    fun tearDown() {
        unmockkStatic(Log::class)
    }

    @Test(timeout = 60_000)
    fun aMigratedSlotKeepsItsProfileAndPresetAndAppliesToTheVirtualA3954() = runBlocking {
        val root = temporaryFolder.newFolder("update")
        val paths = legacyPaths(root)
        val fixture = createLegacyData(paths.source)
        // The application data directory also holds the widget and tile state and
        // the application preferences; the migration may only add the retained
        // snapshot and the store, so every existing file is compared byte for byte.
        File(root, "datastore").mkdirs()
        File(root, "datastore/setting_widget.preferences_pb").writeBytes(byteArrayOf(1, 2, 3, 4))
        File(root, "shared_prefs").mkdirs()
        File(root, "shared_prefs/preferences.xml")
            .writeText("<map><int name=\"tile\" value=\"7\" /></map>")
        val directoryBefore = directorySnapshot(root)

        assertEquals(
            "the first start publishes the migrated store",
            ModularLegacyMigrationOutcome.IMPORTED,
            migrateLegacyProfileStore(paths.source, paths.backup, paths.destination),
        )
        val directoryAfter = directorySnapshot(root)
        directoryBefore.forEach { (path, bytes) ->
            assertArrayEquals(
                "the migration must not change $path",
                bytes,
                directoryAfter[path],
            )
        }
        assertEquals(
            "the migration only publishes the retained snapshot and the store",
            setOf("legacy-profiles.sqlite", "profiles.json"),
            directoryAfter.keys - directoryBefore.keys,
        )
        assertTrue("the retained 1.x snapshot is kept", File(paths.backup).exists())
        assertEquals(
            "a repeated start activates the same store",
            ModularLegacyMigrationOutcome.ALREADY_ACTIVE,
            migrateLegacyProfileStore(paths.source, paths.backup, paths.destination),
        )

        // The saved device stays in the 1.x database and the database stays
        // writable for the manual profile import path.
        newSession(paths.source).use { legacy ->
            assertEquals(listOf(fixture.device), legacy.pairedDevices())
            legacy.pair(PairedDevice("00:00:00:00:00:01", "SoundcoreA3028", true))
            assertEquals(2, legacy.pairedDevices().size)
        }
        assertEquals(
            "a later successful start does not import the edited source again",
            ModularLegacyMigrationOutcome.ALREADY_ACTIVE,
            migrateLegacyProfileStore(paths.source, paths.backup, paths.destination),
        )

        // A Room slot stores the model and the preset name it had in 1.x.
        val slot = QuickPresetSlot(deviceModel = fixture.model, slotIndex = 0, name = fixture.preset)
        val storedPresets = MigratedStoredQuickPresets(paths.destination, Dispatchers.IO, emptyFlow())
        assertEquals(
            listOf(fixture.preset),
            (storedPresets.names(slot.deviceModel) as StoredQuickPresetNames.Available).names,
        )
        assertEquals(
            "the public model code resolves to the same slots",
            listOf(fixture.preset),
            (storedPresets.names("A3954") as StoredQuickPresetNames.Available).names,
        )
        assertEquals(
            emptyList<String>(),
            (storedPresets.names("SoundcoreA3062") as StoredQuickPresetNames.Available).names,
        )
        assertTrue(
            "the stored quick preset and profile keep their model and name",
            storedQuickPresetNames(paths.destination, fixture.model).contains(fixture.preset),
        )

        val modularDeviceService = ModularDeviceService()
        try {
            modularDeviceService.openSession()
            val ready = withTimeout(30.seconds) {
                modularDeviceService.publishedSession.first {
                    it.view.connection is ModularConnection.Ready
                }
            }
            val token = requireNotNull(ready.token)

            val applied = storedPresets.apply(
                modularDeviceService,
                slot.deviceModel,
                slot.name,
                token,
            )
            val outcome = applied.outcome
            assertTrue("the migrated preset is confirmed: $outcome", outcome is ModularPilotWriteOutcome.Applied)
            val snapshot = (outcome as ModularPilotWriteOutcome.Applied).snapshot
            assertEquals(ModularPilotMode.NORMAL, snapshot.mode)
            assertEquals(6, snapshot.modePosition)
            assertEquals(fixture.expectedModularGains(), snapshot.equalizer?.gainsTenths)
            assertEquals(
                "the applied fields are the stored mode and curve",
                0,
                applied.omittedFields,
            )
        } finally {
            runBlocking { modularDeviceService.closeSession() }
        }
    }

    @Test(timeout = 60_000)
    fun aMissingStoreLeavesTheSlotsEmptyInsteadOfFailingTheScreen() = runBlocking {
        val root = temporaryFolder.newFolder("empty")
        val destination = File(root, "profiles.json").path

        assertEquals(emptyList<String>(), storedQuickPresetNames(destination, "SoundcoreA3954"))
    }

    @Test(timeout = 60_000)
    fun aMigratedPresetOfAnotherModelIsNotAppliedToTheConnectedDevice() = runBlocking {
        val root = temporaryFolder.newFolder("mismatch")
        val paths = legacyPaths(root)
        val fixture = createLegacyData(paths.source)
        migrateLegacyProfileStore(paths.source, paths.backup, paths.destination)
        val storedPresets = MigratedStoredQuickPresets(paths.destination, Dispatchers.IO, emptyFlow())
        val modularDeviceService = ModularDeviceService()
        try {
            modularDeviceService.openSession()
            val ready = withTimeout(30.seconds) {
                modularDeviceService.publishedSession.first {
                    it.view.connection is ModularConnection.Ready
                }
            }
            val failure = runCatching {
                storedPresets.apply(
                    modularDeviceService,
                    // The slot of another model with the same name must not be
                    // applied to the connected A3954.
                    "SoundcoreA3062",
                    fixture.preset,
                    requireNotNull(ready.token),
                )
            }.exceptionOrNull()
            assertTrue(
                "the mismatched slot must be refused: $failure",
                failure is ModularServiceException.StoredPresetNotFound,
            )
        } finally {
            runBlocking { modularDeviceService.closeSession() }
        }
    }

    private fun legacyPaths(root: File): LegacyProfilePaths = LegacyProfilePaths(
        source = File(root, "openscq30_lib.sqlite").path,
        backup = File(root, "legacy-profiles.sqlite").path,
        destination = File(root, "profiles.json").path,
        marker = File(root, "profiles-migration.json").path,
    )

    /** Every file below the application data directory with its bytes. */
    private fun directorySnapshot(root: File): Map<String, ByteArray> = root
        .walkTopDown()
        .filter(File::isFile)
        .associate { file -> file.relativeTo(root).path to file.readBytes() }

    /** The known curve the test stores in the 1.x profile and quick preset. */
    private fun legacyCurve(): List<Short> = listOf(-120, 0, 30, -30, 0, 0, 0, 0)

    private suspend fun createLegacyData(source: String): LegacyFixture {
        newSession(source).use { session ->
            val model = MODEL
            val address = session.listDemoDevices(model).first().macAddress
            session.pair(PairedDevice(address, model, true))
            ManualConnectionBackends(unusedBackend).use { backends ->
                val device = session.connectWithBackends(backends, address)
                DeviceConnectionManager(device).use { manager ->
                    val handle = manager.device
                    handle.setSettingValues(
                        listOf(
                            SettingIdValuePair("ambientSoundMode", "Normal".toValue()),
                            SettingIdValuePair("volumeAdjustments", legacyCurve().toValue()),
                        ),
                    )
                    val curve =
                        (handle.setting("volumeAdjustments") as Setting.EqualizerSetting).value
                    handle.setSettingValues(
                        listOf(
                            SettingIdValuePair(
                                "customEqualizerProfile",
                                Value.ModifiableSelectCommand(
                                    ModifiableSelectCommandInner.Add(PROFILE),
                                ),
                            ),
                        ),
                    )
                    val quickPresets = session.quickPresetHandler()
                    quickPresets.save(handle, PRESET)
                    quickPresets.toggleField(handle, PRESET, "ambientSoundMode", true)
                    quickPresets.toggleField(handle, PRESET, "volumeAdjustments", true)
                    return LegacyFixture(
                        device = PairedDevice(address, model, true),
                        model = model,
                        preset = PRESET,
                        curve = curve,
                    )
                }
            }
        }
    }

    private data class LegacyFixture(
        val device: PairedDevice,
        val model: String,
        val preset: String,
        val curve: List<Short>,
    ) {
        /**
         * The curve the modular session should confirm: the model's measured
         * ten bands, with the 1.x visible bands first and the remaining bands at
         * zero, exactly as the legacy handler normalized an imported curve.
         */
        fun expectedModularGains(): List<Int> {
            val bands = curve.take(10).map { it.toInt() } + List((10 - curve.size).coerceAtLeast(0)) { 0 }
            return bands
        }
    }

    private companion object {
        const val MODEL = "SoundcoreA3954"
        const val PRESET = "В дороге"
        const val PROFILE = "В дороге"
    }
}
