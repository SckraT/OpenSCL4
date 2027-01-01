package io.github.sckrat.openscl4.features.migration

import io.github.sckrat.openscl4.lib.bindings.LegacyMigrationMarkerState
import io.github.sckrat.openscl4.lib.bindings.ModularLegacyMigrationException
import java.io.File
import java.util.concurrent.atomic.AtomicInteger
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * First-launch sequencing of the shared 1.x profile migration.
 *
 * The shared storage layer owns the actual import, the retained snapshot and the
 * atomic activation; these tests pin the Android process contract: one attempt at
 * a time, no attempt on a fresh install, a retry from the retained snapshot, a
 * typed failure that keeps the 1.x data, an explicit retry, and the marker that
 * separates a completed migration from a store written by an earlier build.
 */
class LegacyProfileMigrationTest {
    private val paths = LegacyProfilePaths(
        source = "/app/openscq30_lib.sqlite",
        backup = "/app/legacy-profiles.sqlite",
        destination = "/app/profiles.json",
        marker = "/app/profiles-migration.json",
    )

    @Test
    fun anExhaustedRevisionCounterKeepsItsTypedMigrationCause() {
        val mapped = ModularLegacyMigrationException.StoreRevisionExhausted().toMigrationException()
        assertEquals(LegacyProfileMigrationFailure.STORE_REVISION_EXHAUSTED, mapped.asMigrationFailure())
    }

    private val migrationCalls = AtomicInteger(0)
    private val markerWrites = AtomicInteger(0)
    private val markerImports = mutableListOf<Boolean>()

    private fun migration(
        sourceExists: Boolean = true,
        storeExists: Boolean = false,
        backupExists: Boolean = false,
        marker: LegacyMigrationMarkerState = LegacyMigrationMarkerState.Absent,
        result: Result<LegacyProfileMigrationResult> = Result.success(
            LegacyProfileMigrationResult.IMPORTED,
        ),
        markerWriteFailure: Throwable? = null,
        storeState: LegacyStoreState = LegacyStoreState.Present,
    ): LegacyProfileMigration = LegacyProfileMigration.forTest(
        paths = paths,
        dispatcher = Dispatchers.Default,
        migrate = {
            migrationCalls.incrementAndGet()
            result
        },
        sourceExists = { sourceExists },
        storeExists = { storeExists },
        backupExists = { backupExists },
        storeState = { storeState },
        readMarker = { marker },
        writeMarker = { _, imported ->
            markerWriteFailure?.let { throw it }
            markerWrites.incrementAndGet()
            markerImports += imported
        },
    )

    @Test
    fun catalog_selection_precedes_even_a_completed_profile_import_marker() = runBlocking {
        var fail = true
        var markerReads = 0
        val migration = LegacyProfileMigration.forTest(
            paths = paths,
            dispatcher = Dispatchers.IO,
            prepareDatabase = {
                if (fail) throw legacyProfileMigrationFailure(LegacyProfileMigrationFailure.DATABASE_AMBIGUOUS)
            },
            migrate = { error("completed profile import must never run again") },
            sourceExists = { true },
            storeExists = { true },
            readMarker = {
                markerReads++
                LegacyMigrationMarkerState.Complete(imported = true)
            },
        )
        assertEquals(
            LegacyProfileMigrationState.Failed(LegacyProfileMigrationFailure.DATABASE_AMBIGUOUS),
            migration.ensureMigrated(),
        )
        assertEquals(0, markerReads)
        fail = false
        assertEquals(
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.IMPORTED),
            migration.ensureMigrated(),
        )
        assertEquals(1, markerReads)
    }

    @Test
    fun aFreshInstallDoesNotRunTheMigration() = runBlocking {
        val migration = migration(sourceExists = false, storeExists = false, backupExists = false)

        assertEquals(LegacyProfileMigrationState.NotNeeded, migration.ensureMigrated())
        assertEquals(0, migrationCalls.get())
        assertEquals(0, markerWrites.get())
    }

    @Test
    fun aRetainedSnapshotAloneRetriesTheInterruptedMigration() = runBlocking {
        // The source was removed after an interrupted attempt; the retained
        // snapshot still supplies the data and the gate must not report a fresh
        // install.
        val migration = migration(sourceExists = false, storeExists = false, backupExists = true)

        assertEquals(
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.IMPORTED),
            migration.ensureMigrated(),
        )
        assertEquals(1, migrationCalls.get())
        assertEquals(1, markerWrites.get())
    }

    @Test
    fun aStoreWithoutAMarkerIsStillMigratedAndMarked() = runBlocking {
        // A earlier build may have saved its own profiles before the update; the
        // existing store alone is not a completed 1.x migration.
        val migration = migration(sourceExists = true, storeExists = true)

        assertEquals(
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.IMPORTED),
            migration.ensureMigrated(),
        )
        assertEquals(1, migrationCalls.get())
        assertEquals("the completed migration is marked", 1, markerWrites.get())
    }

    @Test
    fun aCompletedMarkerSkipsTheSharedMigration() = runBlocking {
        val migration = migration(
            sourceExists = true,
            storeExists = true,
            marker = LegacyMigrationMarkerState.Complete(imported = true),
        )

        assertEquals(
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.IMPORTED),
            migration.ensureMigrated(),
        )
        assertEquals("a marked migration must not run again", 0, migrationCalls.get())
        assertEquals(0, markerWrites.get())
    }

    @Test
    fun aCompletedMarkerWithALostStoreRepairsItFromTheRetainedData() = runBlocking {
        val migration = migration(
            sourceExists = false,
            storeExists = false,
            backupExists = true,
            marker = LegacyMigrationMarkerState.Complete(imported = true),
            storeState = LegacyStoreState.Missing,
        )

        // The marker says the migration finished, but the store was lost in a
        // partial restore; the retained snapshot rebuilds it and the marker keeps
        // the imported outcome.
        assertEquals(
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.IMPORTED),
            migration.ensureMigrated(),
        )
        assertEquals(1, migrationCalls.get())
        assertEquals(listOf(true), markerImports)
    }

    @Test
    fun aCompletedMarkerWithALostStoreAndNoRetainedDataIsATypedCause() = runBlocking {
        val migration = migration(
            sourceExists = false,
            storeExists = false,
            backupExists = false,
            marker = LegacyMigrationMarkerState.Complete(imported = true),
            storeState = LegacyStoreState.Missing,
            result = Result.failure(
                legacyProfileMigrationFailure(LegacyProfileMigrationFailure.LEGACY_DATABASE),
            ),
        )

        assertEquals(
            LegacyProfileMigrationState.Failed(LegacyProfileMigrationFailure.LEGACY_DATABASE),
            migration.ensureMigrated(),
        )
        assertEquals("the repair was attempted", 1, migrationCalls.get())
        assertEquals("a failed repair writes no marker", 0, markerWrites.get())
    }

    @Test
    fun aCompletedMarkerWithAnUnreadableStoreIsATypedCause() = runBlocking {
        val migration = migration(
            sourceExists = true,
            storeExists = true,
            marker = LegacyMigrationMarkerState.Complete(imported = false),
            storeState = LegacyStoreState.Unreadable,
        )

        assertEquals(
            LegacyProfileMigrationState.Failed(LegacyProfileMigrationFailure.STORE_UNREADABLE),
            migration.ensureMigrated(),
        )
        assertEquals("a damaged store is reported, not overwritten", 0, migrationCalls.get())
        assertEquals(0, markerWrites.get())
    }

    @Test
    fun anActivatedExistingStoreIsMarkedAsNotImported() = runBlocking {
        val migration = migration(
            result = Result.success(LegacyProfileMigrationResult.ALREADY_ACTIVE),
        )

        assertEquals(
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.ALREADY_ACTIVE),
            migration.ensureMigrated(),
        )
        assertEquals(
            "the marker records that no 1.x records were imported",
            listOf(false),
            markerImports,
        )
    }

    @Test
    fun aMarkerWithoutTheImportedFlagReadsAsIncomplete() {
        // The first marker format wrote `imported = false` when the shared
        // activation only found an existing store. That is not a completed
        // import: the 1.x records were never merged.
        val directory = createTempDir("legacy-marker")
        try {
            val markerPaths = LegacyProfilePaths(
                source = File(directory, "openscq30_lib.sqlite").path,
                backup = File(directory, "legacy-profiles.sqlite").path,
                destination = File(directory, "profiles.json").path,
                marker = File(directory, "profiles-migration.json").path,
            )
            File(markerPaths.marker).writeText("""{"schemaVersion":1}""")
            assertEquals(
                LegacyMigrationMarkerState.Incomplete,
                readMarkerFile(markerPaths),
            )
            File(markerPaths.marker).writeText("""{"schemaVersion":1,"imported":true}""")
            assertEquals(
                LegacyMigrationMarkerState.Complete(imported = true),
                readMarkerFile(markerPaths),
            )
        } finally {
            directory.deleteRecursively()
        }
    }

    @Test
    fun anIncompleteFirstFormatMarkerRunsTheMergeAgain() = runBlocking {
        // The old marker claimed completion without merging; the 1.x records are
        // still merged from the retained snapshot and the current marker records it.
        val migration = migration(
            sourceExists = true,
            storeExists = true,
            marker = LegacyMigrationMarkerState.Incomplete,
        )

        assertEquals(
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.IMPORTED),
            migration.ensureMigrated(),
        )
        assertEquals("an incomplete marker is not trusted", 1, migrationCalls.get())
        assertEquals(listOf(true), markerImports)
    }

    @Test
    fun anIncompleteMarkerWithOnlyTheRetainedSnapshotAlsoMerges() = runBlocking {
        val migration = migration(
            sourceExists = false,
            storeExists = true,
            backupExists = true,
            marker = LegacyMigrationMarkerState.Incomplete,
            result = Result.success(LegacyProfileMigrationResult.ALREADY_ACTIVE),
        )

        assertEquals(
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.ALREADY_ACTIVE),
            migration.ensureMigrated(),
        )
        assertEquals(1, migrationCalls.get())
        assertEquals(
            "a merge that added nothing is recorded in the current marker format",
            listOf(false),
            markerImports,
        )
    }

    @Test
    fun aPublishedStoreWithoutLegacyDataIsACompletedState() = runBlocking {
        // The source and its retained snapshot are gone (a partial restore or a
        // manual cleanup), so there is nothing left to merge: the store an earlier build
        // saved is the completed library the user already has.
        val migration = migration(sourceExists = false, storeExists = true, backupExists = false)

        assertEquals(
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.ALREADY_ACTIVE),
            migration.ensureMigrated(),
        )
        assertEquals("a store-only start does not run the shared merge", 0, migrationCalls.get())
        assertEquals(
            "the completed marker records that nothing was imported",
            listOf(false),
            markerImports,
        )

        // A repeated start keeps the completed state and does not rewrite the marker.
        assertEquals(
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.ALREADY_ACTIVE),
            migration.ensureMigrated(),
        )
        assertEquals(1, markerWrites.get())
    }

    @Test
    fun anIncompleteMarkerWithOnlyAPublishedStoreIsCompletedWithoutAMerge() = runBlocking {
        // The first marker format said a store was activated but never merged; with
        // no 1.x data left there is nothing to merge, so the store is the completed
        // state and the marker is rewritten instead of leaving a permanent failure.
        val migration = migration(
            sourceExists = false,
            storeExists = true,
            backupExists = false,
            marker = LegacyMigrationMarkerState.Incomplete,
        )

        assertEquals(
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.ALREADY_ACTIVE),
            migration.ensureMigrated(),
        )
        assertEquals("the v1 marker is rewritten without a merge", 0, migrationCalls.get())
        assertEquals(listOf(false), markerImports)
    }

    @Test
    fun aStoreOnlyStartDoesNotHideAnUnreadableStore() = runBlocking {
        val migration = migration(
            sourceExists = false,
            storeExists = true,
            backupExists = false,
            storeState = LegacyStoreState.Unreadable,
        )

        assertEquals(
            LegacyProfileMigrationState.Failed(LegacyProfileMigrationFailure.STORE_UNREADABLE),
            migration.ensureMigrated(),
        )
        assertEquals(0, markerWrites.get())
    }

    @Test
    fun anUnsupportedMarkerIsATypedCauseWithoutAWrite() = runBlocking {
        val migration = migration(
            sourceExists = true,
            marker = LegacyMigrationMarkerState.Unsupported(version = 7),
        )

        assertEquals(
            LegacyProfileMigrationState.Failed(
                LegacyProfileMigrationFailure.MIGRATION_MARKER_UNSUPPORTED,
            ),
            migration.ensureMigrated(),
        )
        assertEquals(0, migrationCalls.get())
        assertEquals(0, markerWrites.get())
    }

    @Test
    fun aDamagedMarkerIsATypedCauseWithoutAWrite() = runBlocking {
        val migration = migration(sourceExists = true, marker = LegacyMigrationMarkerState.Invalid)

        assertEquals(
            LegacyProfileMigrationState.Failed(
                LegacyProfileMigrationFailure.MIGRATION_MARKER_INVALID,
            ),
            migration.ensureMigrated(),
        )
        assertEquals(0, migrationCalls.get())
    }

    @Test
    fun aMarkerWriteFailureKeepsItsTypedCauseAndARetryMarksTheStore() = runBlocking {
        var writeFailure: Throwable? = java.io.IOException("the data directory is read-only")
        val manager = LegacyProfileMigration.forTest(
            paths = paths,
            dispatcher = Dispatchers.Default,
            migrate = {
                migrationCalls.incrementAndGet()
                Result.success(LegacyProfileMigrationResult.IMPORTED)
            },
            sourceExists = { true },
            storeExists = { false },
            backupExists = { false },
            storeState = { LegacyStoreState.Present },
            readMarker = { LegacyMigrationMarkerState.Absent },
            writeMarker = { _, imported ->
                writeFailure?.let { throw it }
                markerWrites.incrementAndGet()
                markerImports += imported
            },
        )

        assertEquals(
            LegacyProfileMigrationState.Failed(LegacyProfileMigrationFailure.MIGRATION_MARKER_IO),
            manager.ensureMigrated(),
        )
        writeFailure = null
        assertEquals(
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.IMPORTED),
            manager.ensureMigrated(),
        )
        assertEquals(2, migrationCalls.get())
        assertEquals(1, markerWrites.get())
    }

    @Test
    fun theFirstStartImportsAndTheSecondOneActivatesTheSameStore() = runBlocking {
        val migration = migration()

        assertEquals(
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.IMPORTED),
            migration.ensureMigrated(),
        )
        assertEquals(1, migrationCalls.get())
        assertEquals(
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.IMPORTED),
            migration.ensureMigrated(),
        )
        assertEquals("a completed migration must not import again", 1, migrationCalls.get())
    }

    @Test
    fun aStartRequestRunsOneAttempt() = runBlocking {
        val migration = migration()

        migration.start()
        migration.start()
        val state = withTimeout(10.seconds) {
            migration.state.first { it is LegacyProfileMigrationState.Completed }
        }

        assertEquals(
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.IMPORTED),
            state,
        )
        assertEquals(1, migrationCalls.get())
    }

    @Test
    fun aFailedMigrationKeepsTheCauseAndARetryPublishesTheData() = runBlocking {
        var result: Result<LegacyProfileMigrationResult> = Result.failure(
            legacyProfileMigrationFailure(LegacyProfileMigrationFailure.INVALID_LEGACY_RECORD),
        )
        val migration = LegacyProfileMigration.forTest(
            paths = paths,
            dispatcher = Dispatchers.Default,
            migrate = {
                migrationCalls.incrementAndGet()
                result
            },
            sourceExists = { true },
            storeExists = { false },
            backupExists = { false },
            storeState = { LegacyStoreState.Present },
            readMarker = { LegacyMigrationMarkerState.Absent },
            writeMarker = { _, imported ->
                markerWrites.incrementAndGet()
                markerImports += imported
            },
        )

        assertEquals(
            LegacyProfileMigrationState.Failed(LegacyProfileMigrationFailure.INVALID_LEGACY_RECORD),
            migration.ensureMigrated(),
        )
        assertEquals(
            "a failed attempt keeps its cause until the explicit retry",
            LegacyProfileMigrationState.Failed(LegacyProfileMigrationFailure.INVALID_LEGACY_RECORD),
            migration.state.value,
        )

        result = Result.success(LegacyProfileMigrationResult.IMPORTED)
        assertEquals(
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.IMPORTED),
            migration.ensureMigrated(),
        )
        assertEquals(2, migrationCalls.get())
        assertEquals(1, markerWrites.get())
    }

    @Test
    fun anUnexpectedThrowableIsTypedInsteadOfLeavingTheMigrationRunning() = runBlocking {
        val migration = LegacyProfileMigration.forTest(
            paths = paths,
            dispatcher = Dispatchers.Default,
            migrate = {
                migrationCalls.incrementAndGet()
                throw IllegalStateException("the bridge failed outside its vocabulary")
            },
            sourceExists = { true },
            storeExists = { false },
            backupExists = { false },
            storeState = { LegacyStoreState.Present },
            readMarker = { LegacyMigrationMarkerState.Absent },
            writeMarker = { _, imported ->
                markerWrites.incrementAndGet()
                markerImports += imported
            },
        )

        assertEquals(
            LegacyProfileMigrationState.Failed(LegacyProfileMigrationFailure.UNEXPECTED),
            migration.ensureMigrated(),
        )
        assertFalse(migration.state.value is LegacyProfileMigrationState.Running)
        assertEquals(0, markerWrites.get())
    }

    @Test
    fun concurrentCallersShareOneAttempt() = runBlocking {
        val migration = LegacyProfileMigration.forTest(
            paths = paths,
            dispatcher = Dispatchers.Default,
            migrate = {
                migrationCalls.incrementAndGet()
                Thread.sleep(50)
                Result.success(LegacyProfileMigrationResult.IMPORTED)
            },
            sourceExists = { true },
            storeExists = { false },
            backupExists = { false },
            storeState = { LegacyStoreState.Present },
            readMarker = { LegacyMigrationMarkerState.Absent },
            writeMarker = { _, imported ->
                markerWrites.incrementAndGet()
                markerImports += imported
            },
        )

        val first = async(Dispatchers.Default) { migration.ensureMigrated() }
        val second = async(Dispatchers.Default) { migration.ensureMigrated() }
        assertEquals(first.await(), second.await())
        assertEquals(1, migrationCalls.get())
    }

    @Test
    fun thePathsAddressTheLegacyDataInTheApplicationDataDirectory() {
        val dataDir = File("/data/user/0/io.github.sckrat.openscl4")
        val paths = LegacyProfilePaths.forAppDataDir(dataDir)

        assertEquals(File(dataDir, "openscl4.sqlite").path, paths.source)
        assertEquals(File(dataDir, "legacy-profiles.sqlite").path, paths.backup)
        assertEquals(File(dataDir, "profiles.json").path, paths.destination)
        assertEquals(File(dataDir, "profiles-migration.json").path, paths.marker)
        assertEquals(
            "the migration paths must be distinct",
            4,
            setOf(paths.source, paths.backup, paths.destination, paths.marker).size,
        )
    }

    @Test
    fun theMarkerRoundTripsThroughItsVersionedFile() {
        val directory = createTempDir("marker")
        try {
            val markerPaths = LegacyProfilePaths(
                source = File(directory, "openscq30_lib.sqlite").path,
                backup = File(directory, "legacy-profiles.sqlite").path,
                destination = File(directory, "profiles.json").path,
                marker = File(directory, "profiles-migration.json").path,
            )
            assertEquals(LegacyMigrationMarkerState.Absent, readMarkerFile(markerPaths))

            writeMarkerFile(markerPaths, imported = true)
            assertEquals(
                LegacyMigrationMarkerState.Complete(imported = true),
                readMarkerFile(markerPaths),
            )
            writeMarkerFile(markerPaths, imported = false)
            assertEquals(
                LegacyMigrationMarkerState.Complete(imported = false),
                readMarkerFile(markerPaths),
            )

            File(markerPaths.marker).writeText("""{"schemaVersion":7}""")
            assertEquals(
                LegacyMigrationMarkerState.Unsupported(7),
                readMarkerFile(markerPaths),
            )

            File(markerPaths.marker).writeText("{not json")
            assertEquals(LegacyMigrationMarkerState.Invalid, readMarkerFile(markerPaths))
        } finally {
            directory.deleteRecursively()
        }
    }

    private fun createTempDir(prefix: String): File = File.createTempFile(prefix, "dir").apply {
        delete()
        mkdirs()
    }
}
