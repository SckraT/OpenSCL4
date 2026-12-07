package com.oppzippy.openscq30.features.migration

import java.io.File
import java.util.concurrent.atomic.AtomicInteger
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Test

/**
 * First-launch sequencing of the shared 1.x profile migration.
 *
 * The shared storage layer owns the actual import, the retained snapshot and the
 * atomic activation; these tests pin the Android process contract: one attempt at
 * a time, no attempt on a fresh install, a typed failure that keeps the 1.x data
 * and an explicit retry, and no second import after a success.
 */
class LegacyProfileMigrationTest {
    private val paths = LegacyProfilePaths(
        source = "/data/user/0/io.github.sckrat.openscl4/openscq30_lib.sqlite",
        backup = "/data/user/0/io.github.sckrat.openscl4/legacy-profiles.sqlite",
        destination = "/data/user/0/io.github.sckrat.openscl4/profiles.json",
    )

    private val migrationCalls = AtomicInteger(0)

    private fun migration(
        sourceExists: Boolean = true,
        storeExists: Boolean = false,
        result: Result<LegacyProfileMigrationResult> = Result.success(
            LegacyProfileMigrationResult.IMPORTED,
        ),
    ): LegacyProfileMigration = LegacyProfileMigration.forTest(
        paths = paths,
        dispatcher = Dispatchers.Default,
        migrate = {
            migrationCalls.incrementAndGet()
            result
        },
        sourceExists = { sourceExists },
        storeExists = { storeExists },
    )

    @Test
    fun aFreshInstallDoesNotRunTheMigration() = runBlocking {
        val migration = migration(sourceExists = false, storeExists = false)

        assertEquals(LegacyProfileMigrationState.NotNeeded, migration.ensureMigrated())
        assertEquals(0, migrationCalls.get())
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
    }

    @Test
    fun aCompletedStoreIsActivatedWithoutTheLegacySource() = runBlocking {
        val migration = LegacyProfileMigration.forTest(
            paths = paths,
            dispatcher = Dispatchers.Default,
            migrate = {
                migrationCalls.incrementAndGet()
                Result.success(LegacyProfileMigrationResult.ALREADY_ACTIVE)
            },
            sourceExists = { false },
            storeExists = { true },
        )

        assertEquals(
            LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.ALREADY_ACTIVE),
            migration.ensureMigrated(),
        )
        assertEquals(
            "the active store is activated without reading a missing source",
            1,
            migrationCalls.get(),
        )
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
        )

        val first = async(Dispatchers.Default) { migration.ensureMigrated() }
        val second = async(Dispatchers.Default) { migration.ensureMigrated() }
        assertEquals(first.await(), second.await())
        assertEquals(1, migrationCalls.get())
    }

    @Test
    fun thePathsAddressTheLegacyDatabaseInTheApplicationDataDirectory() {
        val dataDir = File("/data/user/0/io.github.sckrat.openscl4")
        val paths = LegacyProfilePaths.forAppDataDir(dataDir)

        assertEquals(File(dataDir, "openscq30_lib.sqlite").path, paths.source)
        assertEquals(File(dataDir, "legacy-profiles.sqlite").path, paths.backup)
        assertEquals(File(dataDir, "profiles.json").path, paths.destination)
        assertEquals(
            "the migration paths must be distinct",
            3,
            setOf(paths.source, paths.backup, paths.destination).size,
        )
    }
}
