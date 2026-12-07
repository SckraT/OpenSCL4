package com.oppzippy.openscq30.features.migration

import com.oppzippy.openscq30.lib.bindings.newSession
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/**
 * Production path of the first-launch migration: the exported bridge, its typed
 * error mapping and the completed-migration marker, without mocking either.
 */
class LegacyProfileMigrationBridgeTest {
    @get:Rule
    val temporaryFolder = TemporaryFolder()

    private fun paths(root: File, sourceName: String = "openscq30_lib.sqlite"): LegacyProfilePaths = LegacyProfilePaths(
        source = File(root, sourceName).path,
        backup = File(root, "legacy-profiles.sqlite").path,
        destination = File(root, "profiles.json").path,
        marker = File(root, "profiles-migration.json").path,
    )

    /** Creates the 1.x test database with the 1.x session API. */
    private suspend fun createLegacyDatabase(paths: LegacyProfilePaths) {
        // Opening the 1.x session creates its schema and runs its own migrations.
        newSession(paths.source).use { }
    }

    @Test(timeout = 30_000)
    fun the_exported_migration_maps_its_outcome_and_marks_the_store() = runBlocking {
        val root = temporaryFolder.newFolder("outcome")
        val paths = paths(root)
        createLegacyDatabase(paths)

        assertEquals(
            LegacyProfileMigrationResult.IMPORTED,
            migrateThroughBridge(paths).getOrThrow(),
        )
        assertEquals(LegacyMigrationMarkerState.Absent, readMarkerFile(paths))
        writeMarkerFile(paths, imported = true)
        assertEquals(
            LegacyMigrationMarkerState.Complete(imported = true),
            readMarkerFile(paths),
        )
        assertEquals(
            "a repeated start activates the published store",
            LegacyProfileMigrationResult.ALREADY_ACTIVE,
            migrateThroughBridge(paths).getOrThrow(),
        )
    }

    @Test(timeout = 30_000)
    fun a_corrupt_source_maps_to_the_legacy_database_cause() {
        val root = temporaryFolder.newFolder("corrupt-source")
        val paths = paths(root)
        File(paths.source).writeText("not a sqlite database")

        assertEquals(
            LegacyProfileMigrationFailure.LEGACY_DATABASE,
            migrateThroughBridge(paths).exceptionOrNull()?.asMigrationFailure(),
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
    }

    @Test(timeout = 30_000)
    fun the_production_manager_migrates_once_and_resumes_from_the_marker() = runBlocking {
        val root = temporaryFolder.newFolder("manager")
        val paths = paths(root)
        createLegacyDatabase(paths)
        val manager = LegacyProfileMigration.forTest(
            paths = paths,
            dispatcher = Dispatchers.IO,
            migrate = ::migrateThroughBridge,
            sourceExists = { File(it.source).exists() },
            storeExists = { File(it.destination).exists() },
            backupExists = { File(it.backup).exists() },
            storeState = ::readStoreState,
            readMarker = ::readMarkerFile,
            writeMarker = ::writeMarkerFile,
        )

        assertEquals(
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.IMPORTED),
            manager.ensureMigrated(),
        )
        assertTrue("the completed migration is marked", File(paths.marker).exists())
        assertTrue("the store is published", File(paths.destination).exists())

        // A process restart after the migration is marked does not run it again,
        // even when the 1.x database is already gone.
        File(paths.source).delete()
        val restarted = LegacyProfileMigration.forTest(
            paths = paths,
            dispatcher = Dispatchers.IO,
            migrate = ::migrateThroughBridge,
            sourceExists = { File(it.source).exists() },
            storeExists = { File(it.destination).exists() },
            backupExists = { File(it.backup).exists() },
            storeState = ::readStoreState,
            readMarker = ::readMarkerFile,
            writeMarker = ::writeMarkerFile,
        )
        assertEquals(
            "a restart reports the completed import from the marker",
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.IMPORTED),
            restarted.ensureMigrated(),
        )
    }

    @Test(timeout = 30_000)
    fun a_lost_store_behind_a_live_marker_is_rebuilt_from_the_retained_snapshot() = runBlocking {
        val root = temporaryFolder.newFolder("lost-store")
        val paths = paths(root)
        createLegacyDatabase(paths)
        assertEquals(
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.IMPORTED),
            manager(paths).ensureMigrated(),
        )
        assertEquals(
            "the successful import is marked as imported",
            LegacyMigrationMarkerState.Complete(imported = true),
            readMarkerFile(paths),
        )

        // A partial restore lost the store but kept the marker and the snapshot.
        File(paths.destination).delete()
        assertEquals(
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.IMPORTED),
            manager(paths).ensureMigrated(),
        )
        assertTrue("the repair publishes the store again", File(paths.destination).exists())
        assertEquals(
            LegacyMigrationMarkerState.Complete(imported = true),
            readMarkerFile(paths),
        )
    }

    @Test(timeout = 30_000)
    fun a_lost_store_without_retained_data_is_a_typed_retryable_cause() = runBlocking {
        val root = temporaryFolder.newFolder("lost-store-without-data")
        val paths = paths(root)
        createLegacyDatabase(paths)
        assertEquals(
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.IMPORTED),
            manager(paths).ensureMigrated(),
        )
        File(paths.destination).delete()
        File(paths.source).delete()
        File(paths.backup).delete()

        val state = manager(paths).ensureMigrated()
        assertEquals(
            LegacyProfileMigrationState.Failed(LegacyProfileMigrationFailure.LEGACY_DATABASE),
            state,
        )
        assertTrue("the failure keeps the marker", File(paths.marker).exists())
    }

    @Test(timeout = 30_000)
    fun an_activated_existing_store_is_marked_as_not_imported() = runBlocking {
        val root = temporaryFolder.newFolder("already-active")
        val paths = paths(root)
        createLegacyDatabase(paths)
        assertEquals(
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.IMPORTED),
            manager(paths).ensureMigrated(),
        )
        // A build that saved its own store first: the marker is absent while the
        // store exists, so the shared activation reports an existing store and the
        // marker records that no 1.x records were imported.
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

    private fun manager(paths: LegacyProfilePaths): LegacyProfileMigration = LegacyProfileMigration.forTest(
        paths = paths,
        dispatcher = Dispatchers.IO,
        migrate = ::migrateThroughBridge,
        sourceExists = { File(it.source).exists() },
        storeExists = { File(it.destination).exists() },
        backupExists = { File(it.backup).exists() },
        storeState = ::readStoreState,
        readMarker = ::readMarkerFile,
        writeMarker = ::writeMarkerFile,
    )
}
