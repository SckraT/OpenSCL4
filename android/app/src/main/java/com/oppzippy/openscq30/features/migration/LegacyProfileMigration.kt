package com.oppzippy.openscq30.features.migration

import android.content.Context
import com.oppzippy.openscq30.lib.bindings.AndroidDatabaseMigrationException
import com.oppzippy.openscq30.lib.bindings.ModularLegacyMergeOutcome
import com.oppzippy.openscq30.lib.bindings.ModularLegacyMigrationException
import com.oppzippy.openscq30.lib.bindings.ModularProfileStoreException
import com.oppzippy.openscq30.lib.bindings.mergeLegacyProfileStore
import com.oppzippy.openscq30.lib.bindings.storedProfileStoreSummary
import com.oppzippy.openscq30.lib.hilt.AndroidDatabasePath
import dagger.hilt.android.qualifiers.ApplicationContext
import java.io.File
import java.io.IOException
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import javax.inject.Inject
import javax.inject.Singleton
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

/**
 * Paths of the 1.x data the Android client migrates.
 *
 * The 1.x client kept its profiles, quick presets and saved devices in
 * `openscq30_lib.sqlite` in the application data directory. The database resolver
 * publishes the active copy first. The profile migration keeps its separate
 * retained snapshot beside it and publishes the versioned profile store the
 * modular pilot reads. The marker is written only after the store is published,
 * so an existing store alone is not mistaken for a completed migration when a
 * pilot build stored its own profiles first.
 */
data class LegacyProfilePaths(val source: String, val backup: String, val destination: String, val marker: String) {
    companion object {
        private const val SOURCE = "openscl4.sqlite"
        private const val BACKUP = "legacy-profiles.sqlite"
        private const val DESTINATION = "profiles.json"
        private const val MARKER = "profiles-migration.json"

        /** Paths below the application data directory the 1.x database lives in. */
        fun forAppDataDir(dataDir: File): LegacyProfilePaths = LegacyProfilePaths(
            source = File(dataDir, SOURCE).path,
            backup = File(dataDir, BACKUP).path,
            destination = File(dataDir, DESTINATION).path,
            marker = File(dataDir, MARKER).path,
        )
    }
}

/** Which snapshot is active after the 1.x migration. */
enum class LegacyProfileMigrationResult {
    /** The 1.x profiles and quick presets were published as the active store. */
    IMPORTED,

    /** A complete profile store was already active; the 1.x source was not read. */
    ALREADY_ACTIVE,
}

/** Why the 1.x data could not be migrated; typed so the pilot screen can explain it. */
enum class LegacyProfileMigrationFailure {
    PATHS_OVERLAP,
    DATABASE_AMBIGUOUS,
    DATABASE_INVALID,
    DATABASE_IO,
    IO,
    LEGACY_DATABASE,
    INVALID_LEGACY_RECORD,
    STORE_UNREADABLE,
    UNSUPPORTED_STORE_VERSION,
    INVALID_STORE_DATA,
    STORE_IO,

    /** The destination cannot assign a new record version because its revision counter is exhausted. */
    STORE_REVISION_EXHAUSTED,

    /** The migration marker is not valid JSON. */
    MIGRATION_MARKER_INVALID,

    /** The migration marker carries a version this client does not know. */
    MIGRATION_MARKER_UNSUPPORTED,

    /** The completed migration could not be marked. */
    MIGRATION_MARKER_IO,

    /** The shared migration ended with a failure outside its typed vocabulary. */
    UNEXPECTED,
}

/** Progress of the first-launch 1.x profile migration. */
sealed interface LegacyProfileMigrationState {
    /** The migration has not been started yet. */
    data object NotStarted : LegacyProfileMigrationState

    /** The migration is reading, retaining or publishing the data. */
    data object Running : LegacyProfileMigrationState

    /** A fresh install has neither 1.x data nor a migrated store; nothing to do. */
    data object NotNeeded : LegacyProfileMigrationState

    /** The migration completed and the named snapshot is active. */
    data class Completed(val result: LegacyProfileMigrationResult) : LegacyProfileMigrationState

    /** The migration stopped with a typed cause; the 1.x data is retained and a retry is possible. */
    data class Failed(val failure: LegacyProfileMigrationFailure) : LegacyProfileMigrationState
}

/** What the completed-migration marker says. */
internal sealed interface LegacyMigrationMarkerState {
    /** No completed migration was marked yet. */
    data object Absent : LegacyMigrationMarkerState

    /**
     * The store was published by a completed migration.
     *
     * [imported] records whether the merge actually added 1.x records or only left
     * a store that already held every pair.
     */
    data class Complete(val imported: Boolean) : LegacyMigrationMarkerState

    /**
     * A marker of the first marker format whose migration only activated an
     * existing store and never merged the 1.x records: it is not a completed
     * import, so the shared merge still has to run (and the marker is rewritten
     * in the current format).
     */
    data object Incomplete : LegacyMigrationMarkerState

    /** The marker carries a version this client does not know. */
    data class Unsupported(val version: Int) : LegacyMigrationMarkerState

    /** The marker file is damaged. */
    data object Invalid : LegacyMigrationMarkerState
}

/** The state of the store a completed migration claims it published. */
internal sealed interface LegacyStoreState {
    /** The store exists and is readable. */
    data object Present : LegacyStoreState

    /** The store is missing, for example after a partial restore. */
    data object Missing : LegacyStoreState

    /** The store exists but cannot be read; a repair must not overwrite it. */
    data object Unreadable : LegacyStoreState
}

/** The version of the migration marker this client writes. */
internal const val LEGACY_MIGRATION_MARKER_VERSION = 2

/** The first marker format: its completed state did not record a merge. */
internal const val LEGACY_MIGRATION_MARKER_VERSION_WITHOUT_MERGE = 1

@Serializable
private data class MigrationMarker(
    val schemaVersion: Int,
    // The first marker format may omit the flag; a missing flag reads as "not
    // imported", which makes the current client re-run the merge instead of
    // trusting a marker that never recorded one.
    val imported: Boolean = false,
)

/**
 * Runs the shared 1.x profile merge once at application start.
 *
 * The migration itself is owned by the shared storage layer and already covers
 * source retention, the merge into an existing store, atomic versioned
 * activation and the retry rules. This class adds the Android sequencing: one
 * attempt at a time, an idempotent start, a retry only after a typed failure, a
 * marker written only after the merge published the store and a state the pilot
 * screen can render. It never touches the UI thread.
 *
 * An existing `profiles.json` is not by itself a completed migration: a pilot
 * build may have saved its own profiles before the 1.x data was imported, and an
 * earlier format of this marker recorded a store that was activated without
 * merging. The current marker is written only after the shared merge finished,
 * and it is cross-checked against the store: a lost or unreadable store behind a
 * live marker is a typed cause instead of a silently empty library. A failed
 * marker write keeps the migration failed with its typed cause, so an incomplete
 * import is never reported as active; the explicit retry merges again (which adds
 * nothing) and records the completion.
 */
@Singleton
class LegacyProfileMigration private constructor(
    val paths: LegacyProfilePaths,
    private val dispatcher: CoroutineDispatcher,
    private val migrate: (LegacyProfilePaths) -> Result<LegacyProfileMigrationResult>,
    private val sourceExists: (LegacyProfilePaths) -> Boolean,
    private val storeExists: (LegacyProfilePaths) -> Boolean,
    private val backupExists: (LegacyProfilePaths) -> Boolean,
    private val storeState: (LegacyProfilePaths) -> LegacyStoreState,
    private val readMarker: (LegacyProfilePaths) -> LegacyMigrationMarkerState,
    private val writeMarker: (LegacyProfilePaths, Boolean) -> Unit,
    private val prepareDatabase: () -> Unit = {},
) {
    @Inject
    constructor(@ApplicationContext context: Context, database: AndroidDatabasePath) : this(
        paths = LegacyProfilePaths.forAppDataDir(File(context.applicationInfo.dataDir)),
        dispatcher = Dispatchers.IO,
        migrate = {
            val selected = database.resolve()
            if (selected.legacyProfiles || File(it.backup).exists()) {
                mergeThroughBridge(it.copy(source = selected.path))
            } else {
                Result.failure(legacyProfileMigrationFailure(LegacyProfileMigrationFailure.LEGACY_DATABASE))
            }
        },
        sourceExists = { database.resolve().legacyProfiles },
        storeExists = { File(it.destination).exists() },
        backupExists = { File(it.backup).exists() },
        storeState = ::readStoreState,
        readMarker = ::readMarkerFile,
        writeMarker = ::writeMarkerFile,
        prepareDatabase = { database.resolve() },
    )

    private val scope = CoroutineScope(SupervisorJob() + dispatcher)
    private val lock = Mutex()
    private val startLock = Any()
    private var startRequested = false

    private val _state = MutableStateFlow<LegacyProfileMigrationState>(
        LegacyProfileMigrationState.NotStarted,
    )
    val state: StateFlow<LegacyProfileMigrationState> = _state.asStateFlow()

    /**
     * Starts the migration once.
     *
     * The call returns immediately; the state flow reports progress and the
     * outcome. Repeated calls from the application or a screen do not start a
     * second attempt, and a completed migration is never run again.
     */
    fun start() {
        synchronized(startLock) {
            if (startRequested) return
            startRequested = true
        }
        scope.launch { ensureMigrated() }
    }

    /**
     * Runs the migration or returns the state it already reached.
     *
     * A failed attempt is retried by this call, so the explicit Retry action can
     * reuse the same idempotent entry point. A successful attempt merges again
     * (which adds nothing to a store that already has every pair).
     */
    suspend fun ensureMigrated(): LegacyProfileMigrationState = lock.withLock {
        when (val current = _state.value) {
            is LegacyProfileMigrationState.Completed,
            LegacyProfileMigrationState.NotNeeded,
            -> current

            // A start and the explicit retry share the lock, so `Running` can only
            // be observed by a collector, never by a second caller under the lock.
            LegacyProfileMigrationState.Running -> current

            LegacyProfileMigrationState.NotStarted,
            is LegacyProfileMigrationState.Failed,
            -> runMigration()
        }
    }

    /** Retries a failed migration; a completed or fresh-install result is left alone. */
    fun retry() {
        if (_state.value !is LegacyProfileMigrationState.Failed) return
        scope.launch { ensureMigrated() }
    }

    private suspend fun runMigration(): LegacyProfileMigrationState = withContext(dispatcher) {
        _state.value = LegacyProfileMigrationState.Running
        val state = try {
            prepareDatabase()
            when (val marker = readMarker(paths)) {
                is LegacyMigrationMarkerState.Complete -> markerCompleted(marker)

                is LegacyMigrationMarkerState.Unsupported -> LegacyProfileMigrationState.Failed(
                    LegacyProfileMigrationFailure.MIGRATION_MARKER_UNSUPPORTED,
                )

                LegacyMigrationMarkerState.Invalid -> LegacyProfileMigrationState.Failed(
                    LegacyProfileMigrationFailure.MIGRATION_MARKER_INVALID,
                )

                LegacyMigrationMarkerState.Absent -> migrateUnmarked()

                LegacyMigrationMarkerState.Incomplete -> migrateIncompleteMarker()
            }
        } catch (cancellation: CancellationException) {
            // The application scope is not cancelled while the process lives; an
            // explicit cancellation keeps its own semantics instead of becoming a
            // failed migration.
            throw cancellation
        } catch (failure: Throwable) {
            // The state must never stay Running: an unexpected failure keeps its
            // typed cause and offers the explicit Retry.
            LegacyProfileMigrationState.Failed(failure.asMigrationFailure())
        }
        _state.value = state
        state
    }

    /** Reports a completed migration only while its store is still there. */
    private fun markerCompleted(marker: LegacyMigrationMarkerState.Complete): LegacyProfileMigrationState =
        when (storeState(paths)) {
            LegacyStoreState.Present -> LegacyProfileMigrationState.Completed(
                if (marker.imported) {
                    LegacyProfileMigrationResult.IMPORTED
                } else {
                    LegacyProfileMigrationResult.ALREADY_ACTIVE
                },
            )

            // A restored data directory or a manual removal can lose the store while
            // the marker stays. The retained snapshot (or the source) still rebuilds
            // it, and the marker is rewritten with the observed outcome.
            LegacyStoreState.Missing -> repairMissingStore()

            // A damaged store is reported, not overwritten: the user can restore it
            // and press Retry.
            LegacyStoreState.Unreadable -> LegacyProfileMigrationState.Failed(
                LegacyProfileMigrationFailure.STORE_UNREADABLE,
            )
        }

    /** Rebuilds a store a completed migration claims to have published. */
    private fun repairMissingStore(): LegacyProfileMigrationState = mergeAndMark()

    /** Runs the shared merge and records its completion. */
    private fun mergeAndMark(): LegacyProfileMigrationState {
        val result = migrate(paths).getOrElse { failure ->
            return LegacyProfileMigrationState.Failed(failure.asMigrationFailure())
        }
        try {
            writeMarker(paths, result == LegacyProfileMigrationResult.IMPORTED)
        } catch (cancellation: CancellationException) {
            throw cancellation
        } catch (_: Throwable) {
            // The store may be published, but the import is not recorded as
            // complete: report the typed cause and keep the retry, so the pilot
            // never presents a half-recorded import as the active library.
            return LegacyProfileMigrationState.Failed(
                LegacyProfileMigrationFailure.MIGRATION_MARKER_IO,
            )
        }
        return LegacyProfileMigrationState.Completed(result)
    }

    /** Runs the shared merge when no completed migration is marked yet. */
    private fun migrateUnmarked(): LegacyProfileMigrationState = migrateFromAvailableData()

    /**
     * Runs the shared merge for a marker of the first format whose migration only
     * activated an existing store: that is not a completed import, so the 1.x
     * records are merged from the retained snapshot and the marker is rewritten
     * in the current format.
     */
    private fun migrateIncompleteMarker(): LegacyProfileMigrationState = migrateFromAvailableData()

    /**
     * Merges the 1.x records when the source or its retained snapshot exists, and
     * otherwise treats a published store as the completed state it is.
     *
     * The shared merge needs the 1.x database or its retained snapshot. A store
     * alone — the source was removed after a successful import, or the store was
     * written before any 1.x data existed — has nothing left to merge: the store is
     * the library the client already has. Reporting a merge failure there would hide
     * the user's own presets behind `MIGRATION_INCOMPLETE` forever; the completed
     * marker records the observed state instead.
     */
    private fun migrateFromAvailableData(): LegacyProfileMigrationState {
        // A source or retained snapshot the client still has is attempted even when
        // a store exists, so a corrupt database stays a typed cause with a Retry
        // instead of being silently treated as completed.
        if (sourceExists(paths) || backupExists(paths)) {
            return mergeAndMark()
        }
        if (!storeExists(paths)) {
            // Fresh install: neither 1.x data nor a published store exists, so there
            // is nothing to import or activate.
            return LegacyProfileMigrationState.NotNeeded
        }
        return when (storeState(paths)) {
            // A restored data directory or a manual removal can lose the store while
            // the marker stays; without 1.x data there is nothing to rebuild.
            LegacyStoreState.Missing -> LegacyProfileMigrationState.NotNeeded

            LegacyStoreState.Unreadable -> LegacyProfileMigrationState.Failed(
                LegacyProfileMigrationFailure.STORE_UNREADABLE,
            )

            LegacyStoreState.Present -> completeFromStore()
        }
    }

    /**
     * Records a start that found only a published store as the completed state.
     *
     * The store may hold presets the user saved in a pilot build, and no 1.x data is
     * left to merge into it, so the completed marker says that nothing was imported
     * and the library reads normally without a Retry.
     */
    private fun completeFromStore(): LegacyProfileMigrationState {
        try {
            writeMarker(paths, false)
        } catch (cancellation: CancellationException) {
            throw cancellation
        } catch (_: Throwable) {
            return LegacyProfileMigrationState.Failed(
                LegacyProfileMigrationFailure.MIGRATION_MARKER_IO,
            )
        }
        return LegacyProfileMigrationState.Completed(LegacyProfileMigrationResult.ALREADY_ACTIVE)
    }

    /** Builds a migration over controlled paths and a controlled shared migration for tests. */
    companion object {
        internal fun forTest(
            paths: LegacyProfilePaths,
            dispatcher: CoroutineDispatcher,
            migrate: (LegacyProfilePaths) -> Result<LegacyProfileMigrationResult>,
            sourceExists: (LegacyProfilePaths) -> Boolean,
            storeExists: (LegacyProfilePaths) -> Boolean,
            backupExists: (LegacyProfilePaths) -> Boolean = { false },
            storeState: (LegacyProfilePaths) -> LegacyStoreState = { LegacyStoreState.Present },
            readMarker: (LegacyProfilePaths) -> LegacyMigrationMarkerState = {
                LegacyMigrationMarkerState.Absent
            },
            writeMarker: (LegacyProfilePaths, Boolean) -> Unit = { _, _ -> },
            prepareDatabase: () -> Unit = {},
        ): LegacyProfileMigration = LegacyProfileMigration(
            paths = paths,
            dispatcher = dispatcher,
            migrate = migrate,
            sourceExists = sourceExists,
            storeExists = storeExists,
            backupExists = backupExists,
            storeState = storeState,
            readMarker = readMarker,
            writeMarker = writeMarker,
            prepareDatabase = prepareDatabase,
        )
    }
}

/** The typed failure carried by a migration attempt. */
private class LegacyProfileMigrationException(val failure: LegacyProfileMigrationFailure) : Exception()

/** The typed failure a migration attempt reports. */
internal fun legacyProfileMigrationFailure(failure: LegacyProfileMigrationFailure): Throwable =
    LegacyProfileMigrationException(failure)

/** The typed cause of a migration attempt, keeping a cause outside the vocabulary unexpected. */
internal fun Throwable.asMigrationFailure(): LegacyProfileMigrationFailure = when (this) {
    is LegacyProfileMigrationException -> failure
    is AndroidDatabaseMigrationException.Ambiguous -> LegacyProfileMigrationFailure.DATABASE_AMBIGUOUS
    is AndroidDatabaseMigrationException.InvalidDatabase -> LegacyProfileMigrationFailure.DATABASE_INVALID
    is AndroidDatabaseMigrationException.Io -> LegacyProfileMigrationFailure.DATABASE_IO
    else -> LegacyProfileMigrationFailure.UNEXPECTED
}

/** Runs the exported merge and maps its typed result onto the client vocabulary. */
internal fun mergeThroughBridge(paths: LegacyProfilePaths): Result<LegacyProfileMigrationResult> = try {
    val outcome: ModularLegacyMergeOutcome = mergeLegacyProfileStore(
        paths.source,
        paths.backup,
        paths.destination,
    )
    Result.success(
        if (outcome.imported > 0u) {
            LegacyProfileMigrationResult.IMPORTED
        } else {
            LegacyProfileMigrationResult.ALREADY_ACTIVE
        },
    )
} catch (failure: ModularLegacyMigrationException) {
    Result.failure(failure.toMigrationException())
} catch (cancellation: CancellationException) {
    throw cancellation
} catch (failure: Throwable) {
    // A failure outside the shared vocabulary still keeps a typed state and the
    // explicit Retry; it is never left as Running.
    Result.failure(legacyProfileMigrationFailure(LegacyProfileMigrationFailure.UNEXPECTED))
}

/** Reads the completed-migration marker written after the shared merge. */
internal fun readMarkerFile(paths: LegacyProfilePaths): LegacyMigrationMarkerState {
    val file = File(paths.marker)
    if (!file.exists()) return LegacyMigrationMarkerState.Absent
    return try {
        val marker = Json.decodeFromString<MigrationMarker>(file.readText())
        when {
            marker.schemaVersion > LEGACY_MIGRATION_MARKER_VERSION ->
                LegacyMigrationMarkerState.Unsupported(marker.schemaVersion)

            // The first format only recorded whether the shared activation created
            // the store; `imported = false` meant the 1.x records were never
            // merged. That is not a completed import.
            marker.schemaVersion == LEGACY_MIGRATION_MARKER_VERSION_WITHOUT_MERGE &&
                !marker.imported -> LegacyMigrationMarkerState.Incomplete

            marker.schemaVersion == LEGACY_MIGRATION_MARKER_VERSION_WITHOUT_MERGE ||
                marker.schemaVersion == LEGACY_MIGRATION_MARKER_VERSION ->
                LegacyMigrationMarkerState.Complete(imported = marker.imported)

            else -> LegacyMigrationMarkerState.Unsupported(marker.schemaVersion)
        }
    } catch (_: IOException) {
        LegacyMigrationMarkerState.Invalid
    } catch (_: IllegalArgumentException) {
        // kotlinx.serialization raises IllegalArgumentException for malformed JSON.
        LegacyMigrationMarkerState.Invalid
    }
}

/** Publishes the completed-migration marker with one atomic rename. */
internal fun writeMarkerFile(paths: LegacyProfilePaths, imported: Boolean) {
    val file = File(paths.marker)
    val directory = file.parentFile ?: File(".")
    if (!directory.exists()) {
        directory.mkdirs()
    }
    val temporary = File.createTempFile("profiles-migration", ".tmp", directory)
    try {
        temporary.writeText(
            Json.encodeToString(
                MigrationMarker(
                    schemaVersion = LEGACY_MIGRATION_MARKER_VERSION,
                    imported = imported,
                ),
            ),
        )
        Files.move(
            temporary.toPath(),
            file.toPath(),
            StandardCopyOption.ATOMIC_MOVE,
            StandardCopyOption.REPLACE_EXISTING,
        )
    } finally {
        if (temporary.exists()) temporary.delete()
    }
}

/** Reads the store a completed migration claims to have published. */
internal fun readStoreState(paths: LegacyProfilePaths): LegacyStoreState = try {
    storedProfileStoreSummary(paths.destination)
    LegacyStoreState.Present
} catch (_: ModularProfileStoreException.Missing) {
    LegacyStoreState.Missing
} catch (_: ModularProfileStoreException) {
    LegacyStoreState.Unreadable
}

/** Maps every typed migration error of the bridge onto the client failure vocabulary. */
internal fun ModularLegacyMigrationException.toMigrationException(): Throwable = when (this) {
    is ModularLegacyMigrationException.PathsOverlap ->
        legacyProfileMigrationFailure(LegacyProfileMigrationFailure.PATHS_OVERLAP)

    is ModularLegacyMigrationException.Io ->
        legacyProfileMigrationFailure(LegacyProfileMigrationFailure.IO)

    is ModularLegacyMigrationException.LegacyDatabase ->
        legacyProfileMigrationFailure(LegacyProfileMigrationFailure.LEGACY_DATABASE)

    is ModularLegacyMigrationException.InvalidLegacyRecord ->
        legacyProfileMigrationFailure(LegacyProfileMigrationFailure.INVALID_LEGACY_RECORD)

    is ModularLegacyMigrationException.StoreUnreadable ->
        legacyProfileMigrationFailure(LegacyProfileMigrationFailure.STORE_UNREADABLE)

    is ModularLegacyMigrationException.UnsupportedStoreVersion ->
        legacyProfileMigrationFailure(LegacyProfileMigrationFailure.UNSUPPORTED_STORE_VERSION)

    is ModularLegacyMigrationException.InvalidStoreData ->
        legacyProfileMigrationFailure(LegacyProfileMigrationFailure.INVALID_STORE_DATA)

    is ModularLegacyMigrationException.StoreIo ->
        legacyProfileMigrationFailure(LegacyProfileMigrationFailure.STORE_IO)

    is ModularLegacyMigrationException.StoreRevisionExhausted ->
        legacyProfileMigrationFailure(LegacyProfileMigrationFailure.STORE_REVISION_EXHAUSTED)
}
