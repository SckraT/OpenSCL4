package io.github.sckrat.openscl4.features.modular

import io.github.sckrat.openscl4.features.migration.LegacyProfileMigrationFailure
import io.github.sckrat.openscl4.features.migration.LegacyProfileMigrationState
import io.github.sckrat.openscl4.lib.bindings.ModularProfileStoreException
import io.github.sckrat.openscl4.lib.wrapper.QuickPreset
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** The migrated preset library maps every typed store error of the bridge onto a client cause. */
class StoredQuickPresetMappingTest {
    @get:Rule
    val temporaryFolder = TemporaryFolder()

    @Test
    fun everyTypedStoreErrorMapsToAClientCause() {
        assertEquals(
            StoredQuickPresetFailure.MISSING,
            ModularProfileStoreException.Missing().toStoreFailure(),
        )
        assertEquals(
            StoredQuickPresetFailure.UNREADABLE,
            ModularProfileStoreException.Unreadable().toStoreFailure(),
        )
        assertEquals(
            StoredQuickPresetFailure.UNSUPPORTED_VERSION,
            ModularProfileStoreException.UnsupportedVersion(3u).toStoreFailure(),
        )
        assertEquals(
            StoredQuickPresetFailure.INVALID_DATA,
            ModularProfileStoreException.InvalidData().toStoreFailure(),
        )
    }

    @Test
    fun presetJsonCarriesItsStoredRevisionWithoutChangingLegacyEncoding() {
        val decoded = Json.decodeFromString<List<QuickPreset>>(
            """[{"name":"Поездка","fields":[],"revision":9}]""",
        )
        assertEquals("Поездка", decoded.single().name)
        assertEquals(9L, decoded.single().revision)

        val legacy = Json.encodeToString(QuickPreset("Legacy", emptyList()))
        assertFalse("a preset without a stored revision keeps the legacy JSON shape", legacy.contains("revision"))
        assertEquals(QuickPreset("Legacy", emptyList()), Json.decodeFromString<QuickPreset>(legacy))
    }

    @Test
    fun aMissingStoreYieldsNoIdentities() = runBlocking {
        val root = temporaryFolder.newFolder("identities")
        val store = File(root, "profiles.json").path
        val library = MigratedStoredQuickPresets(store, Dispatchers.IO, emptyFlow())

        assertEquals(
            StoredQuickPresetIdentities.Available(emptyList()),
            library.identities("A3954"),
        )
    }

    @Test
    fun anUnfinishedMigrationReportsIncompleteForIdentitiesAndPresets() = runBlocking {
        val root = temporaryFolder.newFolder("unfinished-migration")
        val store = File(root, "profiles.json").path
        val unfinished = MigratedStoredQuickPresets(
            store,
            Dispatchers.IO,
            emptyFlow(),
            migrationState = {
                LegacyProfileMigrationState.Failed(LegacyProfileMigrationFailure.IO)
            },
        )
        assertEquals(
            StoredQuickPresetIdentities.Failed(StoredQuickPresetFailure.MIGRATION_INCOMPLETE),
            unfinished.identities("A3954"),
        )
        assertEquals(
            StoredQuickPresetsState.Failed(StoredQuickPresetFailure.MIGRATION_INCOMPLETE),
            unfinished.presets("A3954"),
        )
    }
}
