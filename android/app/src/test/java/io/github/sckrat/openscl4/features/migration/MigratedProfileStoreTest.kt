package io.github.sckrat.openscl4.features.migration

import android.util.Log
import io.github.sckrat.openscl4.features.modular.MigratedStoredQuickPresets
import io.github.sckrat.openscl4.features.modular.ModularDeviceService
import io.github.sckrat.openscl4.features.modular.SessionMode
import io.github.sckrat.openscl4.features.modular.SessionWriteOutcome
import io.github.sckrat.openscl4.features.modular.StoredQuickPresetIdentities
import io.github.sckrat.openscl4.features.modular.StoredQuickPresetNames
import io.github.sckrat.openscl4.features.statusnotification.storage.QuickPresetSlot
import io.github.sckrat.openscl4.lib.bindings.ModularConnection
import io.github.sckrat.openscl4.lib.bindings.ModularLegacyMergeOutcome
import io.github.sckrat.openscl4.lib.bindings.ModularSavedDevices
import io.github.sckrat.openscl4.lib.bindings.ModularServiceException
import io.github.sckrat.openscl4.lib.bindings.listAndroidDatabaseCandidates
import io.github.sckrat.openscl4.lib.bindings.mergeLegacyProfileStore
import io.github.sckrat.openscl4.lib.bindings.recoverAndroidDatabase
import io.github.sckrat.openscl4.lib.bindings.resolveAndroidDatabase
import io.github.sckrat.openscl4.lib.bindings.storedQuickPresetNames
import io.github.sckrat.openscl4.lib.wrapper.PairedDevice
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
 * End-to-end update scenario of the Android client on the virtual A3954.
 *
 * A synthetic 1.x database is copied into the app data directory,
 * migrated through the exported UniFFI bridge, resolved by a Room quick-preset
 * slot and applied through the modular session. The 1.x source stays intact for
 * the saved devices and the manual profile import.
 */
class MigratedProfileStoreTest {
    @get:Rule
    val temporaryFolder = TemporaryFolder()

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

    @Test
    fun completedImportSurvivesFirstCatalogPublicationWithADamagedBackup() = runBlocking {
        for (catalogFirst in listOf(false, true)) {
            val root = temporaryFolder.newFolder("completed-import-$catalogFirst")
            val paths = legacyPaths(root)
            val fixture = LegacyProfileFixture.create(paths.source)
            mergeLegacyProfileStore(paths.source, paths.backup, paths.destination)
            writeMarkerFile(paths, imported = true)
            File(paths.backup).writeText("truncated backup")
            val before = directorySnapshot(root)
            val migration = LegacyProfileMigration.forTest(
                paths = paths,
                dispatcher = Dispatchers.IO,
                migrate = ::mergeThroughBridge,
                sourceExists = { File(it.source).exists() },
                storeExists = { File(it.destination).exists() },
                backupExists = { File(it.backup).exists() },
                storeState = ::readStoreState,
                readMarker = ::readMarkerFile,
                prepareDatabase = { resolveAndroidDatabase(root.path) },
            )
            fun checkCatalog() {
                ModularSavedDevices(resolveAndroidDatabase(root.path).path).use {
                    assertEquals(listOf(fixture.device), it.list())
                }
            }

            if (catalogFirst) checkCatalog()
            assertEquals(
                LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.IMPORTED),
                migration.ensureMigrated(),
            )
            checkCatalog()
            val after = directorySnapshot(root)
            before.forEach { (name, bytes) -> assertArrayEquals(bytes, after[name]) }
        }
    }

    @Test
    fun explicitRecoverySuppliesTheSameDatabaseToCatalogAndProfileMigration() {
        val root = temporaryFolder.newFolder("ambiguous-update")
        val paths = legacyPaths(root)
        val fixture = LegacyProfileFixture.create(paths.source)
        val previousActive = File(root, "openscl4.sqlite")
        ModularSavedDevices(previousActive.path).use {
            it.add(PairedDevice("00:00:00:00:00:01", "SoundcoreA3028", true))
        }
        val originalFiles = directorySnapshot(root)
        val candidates = listAndroidDatabaseCandidates(root.path)
        val choice = candidates.single { it.name == File(paths.source).name }
        assertEquals(1uL, choice.devices)
        assertEquals(1uL, choice.profiles)
        assertEquals(1uL, choice.presets)
        val selected = recoverAndroidDatabase(root.path, choice)
        assertTrue(selected.legacyProfiles)
        assertEquals("openscl4-recovered.sqlite", File(selected.path).name)
        val profileSource = resolveAndroidDatabase(root.path).path
        assertEquals(selected.path, profileSource)
        assertEquals(
            ModularLegacyMergeOutcome(imported = 2u),
            mergeLegacyProfileStore(profileSource, paths.backup, paths.destination),
        )
        ModularSavedDevices(resolveAndroidDatabase(root.path).path).use {
            assertEquals(listOf(fixture.device), it.list())
        }
        assertEquals(
            ModularLegacyMergeOutcome(imported = 0u),
            mergeLegacyProfileStore(profileSource, paths.backup, paths.destination),
        )
        val finalFiles = directorySnapshot(root)
        originalFiles.forEach { (name, bytes) -> assertArrayEquals(bytes, finalFiles[name]) }
    }

    @Test(timeout = 60_000)
    fun aMigratedSlotKeepsItsProfileAndPresetAndAppliesToTheVirtualA3954() = runBlocking {
        val root = temporaryFolder.newFolder("update")
        val paths = legacyPaths(root)
        val fixture = LegacyProfileFixture.create(paths.source)
        // The application data directory also holds the widget and tile state and
        // the application preferences; the migration may only add the retained
        // snapshot and the store, so every existing file is compared byte for byte.
        File(root, "datastore").mkdirs()
        File(root, "datastore/setting_widget.preferences_pb").writeBytes(byteArrayOf(1, 2, 3, 4))
        File(root, "shared_prefs").mkdirs()
        File(root, "shared_prefs/preferences.xml")
            .writeText("<map><int name=\"tile\" value=\"7\" /></map>")
        val directoryBefore = directorySnapshot(root)
        val selected = resolveAndroidDatabase(root.path)
        assertTrue(selected.legacyProfiles)
        val active = paths.copy(source = selected.path)

        assertEquals(
            "the first start merges the 1.x profile and quick preset",
            ModularLegacyMergeOutcome(imported = 2u),
            mergeLegacyProfileStore(active.source, active.backup, active.destination),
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
            "the migration publishes the active database, retained profile snapshot and store",
            setOf("openscl4.sqlite", "legacy-profiles.sqlite", "profiles.json"),
            directoryAfter.keys - directoryBefore.keys,
        )
        assertTrue("the retained 1.x snapshot is kept", File(paths.backup).exists())
        assertEquals(
            "a repeated start adds nothing to the same store",
            ModularLegacyMergeOutcome(imported = 0u),
            mergeLegacyProfileStore(active.source, active.backup, active.destination),
        )

        // Saved-device edits affect only the marked active database.
        ModularSavedDevices(active.source).use { savedDevices ->
            assertEquals(listOf(fixture.device), savedDevices.list())
            savedDevices.add(PairedDevice("00:00:00:00:00:01", "SoundcoreA3028", true))
            assertEquals(2, savedDevices.list().size)
        }
        assertEquals(
            "a later successful start does not import the edited source again",
            ModularLegacyMergeOutcome(imported = 0u),
            mergeLegacyProfileStore(active.source, active.backup, active.destination),
        )

        ModularSavedDevices(paths.source).use { retained ->
            assertEquals(listOf(fixture.device), retained.list())
        }
        assertEquals(active.source, resolveAndroidDatabase(root.path).path)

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

            val presetRevision =
                (storedPresets.identities(slot.deviceModel) as StoredQuickPresetIdentities.Available)
                    .identities.single { it.name == slot.name }.revision
            val applied = storedPresets.applyStoredQuickPreset(
                modularDeviceService,
                slot.deviceModel,
                slot.name,
                presetRevision,
                token,
                ready.view.revision.toLong(),
            )
            val outcome = applied.outcome
            assertTrue("the migrated preset is confirmed: $outcome", outcome is SessionWriteOutcome.Applied)
            val snapshot = (outcome as SessionWriteOutcome.Applied).snapshot
            assertEquals(SessionMode.NORMAL, snapshot.mode)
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
        val fixture = LegacyProfileFixture.create(paths.source)
        mergeLegacyProfileStore(paths.source, paths.backup, paths.destination)
        val storedPresets = MigratedStoredQuickPresets(paths.destination, Dispatchers.IO, emptyFlow())
        val modularDeviceService = ModularDeviceService()
        try {
            modularDeviceService.openSession()
            val ready = withTimeout(30.seconds) {
                modularDeviceService.publishedSession.first {
                    it.view.connection is ModularConnection.Ready
                }
            }
            val presetRevision =
                (storedPresets.identities(fixture.model) as StoredQuickPresetIdentities.Available)
                    .identities.single { it.name == fixture.preset }.revision
            val failure = runCatching {
                storedPresets.applyStoredQuickPreset(
                    modularDeviceService,
                    // The slot of another model with the same name must not be
                    // applied to the connected A3954.
                    "SoundcoreA3062",
                    fixture.preset,
                    presetRevision,
                    requireNotNull(ready.token),
                    ready.view.revision.toLong(),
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
}
