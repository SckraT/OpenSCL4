package io.github.sckrat.openscl4.features.migration

import android.app.Application
import androidx.room.Room
import androidx.test.core.app.ApplicationProvider
import io.github.sckrat.openscl4.features.modular.MigratedStoredQuickPresets
import io.github.sckrat.openscl4.features.modular.ModularDeviceService
import io.github.sckrat.openscl4.features.modular.SessionMode
import io.github.sckrat.openscl4.features.modular.SessionWriteOutcome
import io.github.sckrat.openscl4.features.modular.StoredQuickPresetIdentities
import io.github.sckrat.openscl4.features.modular.StoredQuickPresetNames
import io.github.sckrat.openscl4.features.statusnotification.storage.QuickPresetSlot
import io.github.sckrat.openscl4.lib.bindings.ModularConnection
import io.github.sckrat.openscl4.lib.bindings.ModularLegacyMergeOutcome
import io.github.sckrat.openscl4.lib.bindings.mergeLegacyProfileStore
import io.github.sckrat.openscl4.room.AppDatabase
import io.github.sckrat.openscl4.ui.clearQuickPresetSlots
import java.io.File
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/**
 * Update scenario of the Android client with the real Room database.
 *
 * The 1.x quick-preset slot is written and read through the real
 * `QuickPresetSlotDao` (an in-memory Room database on the host JVM through
 * Robolectric, the same generated DAO implementation the app uses), resolved by
 * the model and name it stored against the migrated `ProfileStore`, and applied
 * through the real modular session on the virtual A3954.
 */
@RunWith(RobolectricTestRunner::class)
// API 33 keeps the generated UniFFI binding on its JNA cleaner path: the
// API 34 AndroidSystemCleaner needs a JDK internal package the host JVM does
// not export to Robolectric.
@Config(sdk = [33], application = Application::class)
class MigratedRoomQuickPresetSlotTest {
    @get:Rule
    val temporaryFolder = TemporaryFolder()

    private lateinit var database: AppDatabase

    @Before
    fun setUp() {
        database = Room.inMemoryDatabaseBuilder(
            ApplicationProvider.getApplicationContext(),
            AppDatabase::class.java,
        ).allowMainThreadQueries().build()
    }

    @After
    fun tearDown() {
        database.close()
    }

    @Test(timeout = 60_000)
    fun aSavedRoomSlotResolvesTheMigratedPresetAndAppliesItToTheVirtualA3954() = runBlocking {
        val root = temporaryFolder.newFolder("room-update")
        val paths = LegacyProfilePaths(
            source = File(root, "openscq30_lib.sqlite").path,
            backup = File(root, "legacy-profiles.sqlite").path,
            destination = File(root, "profiles.json").path,
            marker = File(root, "profiles-migration.json").path,
        )
        val fixture = LegacyProfileFixture.create(paths.source)
        assertEquals(
            "the shared merge imports the 1.x profile and quick preset",
            ModularLegacyMergeOutcome(imported = 2u),
            mergeLegacyProfileStore(paths.source, paths.backup, paths.destination),
        )

        // The slot is a real Room row: written through the DAO and read back
        // through the DAO, exactly as the notification slots keep it.
        val dao = database.quickPresetSlotDao()
        dao.upsert(QuickPresetSlot(deviceModel = fixture.model, slotIndex = 0, name = fixture.preset))
        val slot = dao.all(fixture.model).first().single()
        assertEquals(fixture.preset, slot.name)

        val storedPresets = MigratedStoredQuickPresets(
            storePath = paths.destination,
            dispatcher = Dispatchers.IO,
            storeUpdates = emptyFlow(),
        )
        assertEquals(
            "the Room slot resolves by its stored model and name",
            listOf(fixture.preset),
            (storedPresets.names(slot.deviceModel) as StoredQuickPresetNames.Available).names,
        )

        val modularDeviceService = ModularDeviceService()
        try {
            modularDeviceService.openSession()
            val ready = withTimeout(30.seconds) {
                modularDeviceService.publishedSession.first {
                    it.view.connection is ModularConnection.Ready
                }
            }
            val presetRevision =
                (storedPresets.identities(slot.deviceModel) as StoredQuickPresetIdentities.Available)
                    .identities.single { it.name == slot.name }.revision
            val applied = storedPresets.applyStoredQuickPreset(
                modularDeviceService,
                slot.deviceModel,
                slot.name,
                presetRevision,
                requireNotNull(ready.token),
                ready.view.revision.toLong(),
            )
            assertTrue(
                "the migrated preset is confirmed: ${applied.outcome}",
                applied.outcome is SessionWriteOutcome.Applied,
            )
            val snapshot = (applied.outcome as SessionWriteOutcome.Applied).snapshot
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
    fun deletingAStoredPresetClearsRoomSlotsOfBothModelSpellings() = runBlocking {
        val dao = database.quickPresetSlotDao()
        dao.upsert(QuickPresetSlot("SoundcoreA3954", 0, "В дороге"))
        dao.upsert(QuickPresetSlot("A3954", 0, "В дороге"))
        dao.upsert(QuickPresetSlot("A3954", 1, "Другой"))
        dao.upsert(QuickPresetSlot("SoundcoreA3949", 0, "В дороге"))

        clearQuickPresetSlots(dao, "A3954", "В дороге")

        assertTrue(dao.all("SoundcoreA3954").first().isEmpty())
        assertEquals(
            listOf(QuickPresetSlot("A3954", 1, "Другой")),
            dao.all("A3954").first(),
        )
        assertEquals(
            listOf(QuickPresetSlot("SoundcoreA3949", 0, "В дороге")),
            dao.all("SoundcoreA3949").first(),
        )
    }
}
