package io.github.sckrat.openscl4.features.migration

import io.github.sckrat.openscl4.features.modular.MigratedStoredQuickPresets
import io.github.sckrat.openscl4.features.modular.StoredQuickPresetFailure
import io.github.sckrat.openscl4.features.modular.StoredQuickPresetNames
import io.github.sckrat.openscl4.lib.bindings.LegacyMigrationMarkerState
import io.github.sckrat.openscl4.lib.bindings.ModularSavedDevices
import io.github.sckrat.openscl4.lib.bindings.resolveAndroidDatabase
import java.io.File
import java.io.IOException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/**
 * Production path of the first-launch migration: the exported merge, its typed
 * error mapping, the completed-merge marker and the library gate that keeps an
 * incomplete import from being presented as active, without mocking either.
 */
class LegacyProfileMigrationBridgeTest {
    @get:Rule
    val temporaryFolder = TemporaryFolder()

    private fun paths(root: File, sourceName: String = "openscl4.sqlite"): LegacyProfilePaths = LegacyProfilePaths(
        source = File(root, sourceName).path,
        backup = File(root, "legacy-profiles.sqlite").path,
        destination = File(root, "profiles.json").path,
        marker = File(root, "profiles-migration.json").path,
    )

    /** Creates an empty database with the shared SQLite schema. */
    private fun createLegacyDatabase(paths: LegacyProfilePaths) {
        check(File(paths.source).createNewFile())
        ModularSavedDevices(paths.source).use { it.initialize() }
    }

    @Test(timeout = 30_000)
    fun the_direct_update_resolves_the_database_before_the_profile_import() = runBlocking {
        val root = temporaryFolder.newFolder("direct-update")
        val legacy = paths(root, "openscq30_lib.sqlite")
        val fixture = LegacyProfileFixture.create(legacy.source)
        val resolved = resolveAndroidDatabase(root.path)
        assertTrue(resolved.legacyProfiles)
        assertEquals(File(root, "openscl4.sqlite").path, resolved.path)
        val active = legacy.copy(source = resolved.path)
        assertEquals(
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.IMPORTED),
            manager(active).ensureMigrated(),
        )
        ModularSavedDevices(active.source).use { assertEquals(listOf(fixture.device), it.list()) }
        assertTrue(File(legacy.source).exists())
        assertEquals(
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.IMPORTED),
            manager(active).ensureMigrated(),
        )
    }

    @Test(timeout = 30_000)
    fun the_exported_merge_maps_its_outcome_and_marks_the_store() = runBlocking {
        val root = temporaryFolder.newFolder("outcome")
        val paths = paths(root)
        createLegacyDatabase(paths)

        // An empty 1.x database adds no record: the shared merge still publishes
        // the store, and the bridge reports that nothing was imported. A record
        // import through the same bridge is covered by MigratedProfileStoreTest.
        assertEquals(
            LegacyProfileMigrationResult.ALREADY_ACTIVE,
            mergeThroughBridge(paths).getOrThrow(),
        )
        assertEquals(LegacyMigrationMarkerState.Absent, readMarkerFile(paths))
        writeMarkerFile(paths, imported = false)
        assertEquals(
            LegacyMigrationMarkerState.Complete(imported = false),
            readMarkerFile(paths),
        )
        assertEquals(
            "a repeated merge adds nothing and keeps the store",
            LegacyProfileMigrationResult.ALREADY_ACTIVE,
            mergeThroughBridge(paths).getOrThrow(),
        )
    }

    @Test(timeout = 30_000)
    fun a_corrupt_source_maps_to_the_legacy_database_cause() {
        val root = temporaryFolder.newFolder("corrupt-source")
        val paths = paths(root)
        File(paths.source).writeText("not a sqlite database")

        assertEquals(
            LegacyProfileMigrationFailure.LEGACY_DATABASE,
            mergeThroughBridge(paths).exceptionOrNull()?.asMigrationFailure(),
        )
        assertFalse("a failed migration writes no marker", File(paths.marker).exists())
        assertFalse("a failed migration publishes no store", File(paths.destination).exists())
    }

    @Test(timeout = 30_000)
    fun a_damaged_marker_maps_to_its_typed_cause() {
        val root = temporaryFolder.newFolder("marker")
        val paths = paths(root)
        File(paths.marker).writeText("""{"schemaVersion":7}""")

        assertEquals(
            LegacyMigrationMarkerState.Unsupported(7),
            readMarkerFile(paths),
        )
        File(paths.marker).writeText("{not json")
        assertEquals(LegacyMigrationMarkerState.Invalid, readMarkerFile(paths))
        File(paths.marker).writeText("[2,true]")
        assertEquals(LegacyMigrationMarkerState.Invalid, readMarkerFile(paths))
    }

    @Test(timeout = 30_000)
    fun the_production_manager_merges_once_and_resumes_from_the_marker() = runBlocking {
        val root = temporaryFolder.newFolder("manager")
        val paths = paths(root)
        createLegacyDatabase(paths)

        assertEquals(
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.ALREADY_ACTIVE),
            manager(paths).ensureMigrated(),
        )
        assertTrue("the completed migration is marked", File(paths.marker).exists())
        assertTrue("the store is published", File(paths.destination).exists())

        // A process restart after the migration is marked does not run it again,
        // even when the 1.x database is already gone.
        File(paths.source).delete()
        assertEquals(
            "a restart reports the completed merge from the marker",
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.ALREADY_ACTIVE),
            manager(paths).ensureMigrated(),
        )
    }

    @Test(timeout = 30_000)
    fun a_first_format_marker_without_an_import_runs_the_merge() = runBlocking {
        val root = temporaryFolder.newFolder("incomplete-marker")
        val paths = paths(root)
        createLegacyDatabase(paths)
        assertEquals(
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.ALREADY_ACTIVE),
            manager(paths).ensureMigrated(),
        )
        // The first marker format could record a store that was activated without
        // merging the 1.x records. Rewriting the marker to that state must make the
        // next start merge again and record the completion in the current format.
        File(paths.marker).writeText("""{"schemaVersion":1,"imported":false}""")
        assertEquals(
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.ALREADY_ACTIVE),
            manager(paths).ensureMigrated(),
        )
        assertEquals(
            LegacyMigrationMarkerState.Complete(imported = false),
            readMarkerFile(paths),
        )
        assertTrue(
            "the marker is rewritten in the current format",
            File(paths.marker).readText().contains("\"schemaVersion\":2"),
        )
    }

    @Test(timeout = 30_000)
    fun an_incomplete_import_is_not_presented_as_the_active_library() = runBlocking {
        val root = temporaryFolder.newFolder("marker-failure")
        val paths = paths(root)
        createLegacyDatabase(paths)
        var failMarker = true
        val migration = manager(paths) { path, imported ->
            if (failMarker) throw IOException("the data directory is read-only")
            writeMarkerFile(path, imported)
        }
        val library = MigratedStoredQuickPresets(
            storePath = paths.destination,
            dispatcher = Dispatchers.IO,
            storeUpdates = emptyFlow(),
            migrationState = { migration.state.value },
        )

        assertEquals(
            LegacyProfileMigrationState.Failed(LegacyProfileMigrationFailure.MIGRATION_MARKER_IO),
            migration.ensureMigrated(),
        )
        assertTrue(
            "the shared merge publishes the store before the marker fails",
            File(paths.destination).exists(),
        )
        assertEquals(
            "a published store behind a failed marker is not an active import",
            StoredQuickPresetNames.Failed(StoredQuickPresetFailure.MIGRATION_INCOMPLETE),
            library.names("A3954"),
        )

        // The explicit Retry repeats the merge (which adds nothing), records the
        // completion and only then publishes the store as the migrated library.
        failMarker = false
        assertEquals(
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.ALREADY_ACTIVE),
            migration.ensureMigrated(),
        )
        assertEquals(StoredQuickPresetNames.Available(emptyList()), library.names("A3954"))
    }

    @Test(timeout = 30_000)
    fun a_lost_store_behind_a_live_marker_is_rebuilt_from_the_retained_snapshot() = runBlocking {
        val root = temporaryFolder.newFolder("lost-store")
        val paths = paths(root)
        createLegacyDatabase(paths)
        assertEquals(
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.ALREADY_ACTIVE),
            manager(paths).ensureMigrated(),
        )
        assertEquals(
            LegacyMigrationMarkerState.Complete(imported = false),
            readMarkerFile(paths),
        )

        // A partial restore lost the store but kept the marker and the snapshot.
        File(paths.destination).delete()
        val selected = resolveAndroidDatabase(root.path)
        assertEquals(
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.ALREADY_ACTIVE),
            manager(paths.copy(source = selected.path)).ensureMigrated(),
        )
        assertTrue("the repair publishes the store again", File(paths.destination).exists())
        assertEquals(
            LegacyMigrationMarkerState.Complete(imported = false),
            readMarkerFile(paths),
        )
    }

    @Test(timeout = 30_000)
    fun a_lost_store_without_retained_data_is_a_typed_retryable_cause() = runBlocking {
        val root = temporaryFolder.newFolder("lost-store-without-data")
        val paths = paths(root)
        createLegacyDatabase(paths)
        assertEquals(
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.ALREADY_ACTIVE),
            manager(paths).ensureMigrated(),
        )
        File(paths.destination).delete()
        File(paths.source).delete()
        File(paths.backup).delete()

        assertEquals(
            LegacyProfileMigrationState.Failed(LegacyProfileMigrationFailure.LEGACY_DATABASE),
            manager(paths).ensureMigrated(),
        )
        assertTrue("the failure keeps the marker", File(paths.marker).exists())
    }

    @Test(timeout = 30_000)
    fun an_activated_existing_store_is_marked_as_not_imported() = runBlocking {
        val root = temporaryFolder.newFolder("already-active")
        val paths = paths(root)
        createLegacyDatabase(paths)
        assertEquals(
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.ALREADY_ACTIVE),
            manager(paths).ensureMigrated(),
        )
        // A build that saved its own store first: the marker is absent while the
        // store exists, so the merge adds nothing and the marker records that no
        // 1.x records were imported.
        File(paths.marker).delete()
        assertEquals(
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.ALREADY_ACTIVE),
            manager(paths).ensureMigrated(),
        )
        assertEquals(
            LegacyMigrationMarkerState.Complete(imported = false),
            readMarkerFile(paths),
        )
    }

    @Test(timeout = 60_000)
    fun a_store_that_lost_its_source_and_snapshot_is_a_completed_library() = runBlocking {
        val root = temporaryFolder.newFolder("store-only")
        val paths = paths(root)
        val fixture = LegacyProfileFixture.create(paths.source)
        assertEquals(
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.IMPORTED),
            manager(paths).ensureMigrated(),
        )
        // After the successful import the 1.x database, its retained snapshot and the
        // marker are gone (a partial restore or a manual cleanup). The next start has
        // to decide from the store alone instead of failing a merge it cannot run.
        File(paths.source).delete()
        File(paths.backup).delete()
        File(paths.marker).delete()
        val migration = manager(paths)
        val library = MigratedStoredQuickPresets(
            storePath = paths.destination,
            dispatcher = Dispatchers.IO,
            storeUpdates = emptyFlow(),
            migrationState = { migration.state.value },
        )

        assertEquals(
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.ALREADY_ACTIVE),
            migration.ensureMigrated(),
        )
        assertTrue("the store-only state is marked complete", File(paths.marker).exists())
        assertEquals(
            "the user's presets stay readable and the migration is not left incomplete",
            StoredQuickPresetNames.Available(listOf(fixture.preset)),
            library.names(fixture.model),
        )
        assertEquals(
            "a repeated start keeps the completed state",
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.ALREADY_ACTIVE),
            migration.ensureMigrated(),
        )
    }

    private fun manager(
        paths: LegacyProfilePaths,
        writeMarker: (LegacyProfilePaths, Boolean) -> Unit = ::writeMarkerFile,
    ): LegacyProfileMigration = LegacyProfileMigration.forTest(
        paths = paths,
        dispatcher = Dispatchers.IO,
        migrate = ::mergeThroughBridge,
        sourceExists = { File(it.source).exists() },
        storeExists = { File(it.destination).exists() },
        backupExists = { File(it.backup).exists() },
        storeState = ::readStoreState,
        readMarker = ::readMarkerFile,
        writeMarker = writeMarker,
    )
}
