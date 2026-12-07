package com.oppzippy.openscq30.features.migration

import android.content.Context
import com.oppzippy.openscq30.lib.bindings.ModularLegacyMigrationException
import com.oppzippy.openscq30.lib.bindings.ModularLegacyMigrationOutcome
import com.oppzippy.openscq30.lib.bindings.ModularProfileStoreException
import com.oppzippy.openscq30.lib.bindings.migrateLegacyProfileStore
import com.oppzippy.openscq30.lib.bindings.storedProfileStoreSummary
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
 * `openscq30_lib.sqlite` in the application data directory. The migration keeps a
 * retained snapshot beside it and publishes the versioned profile store the
 * modular pilot reads. The marker is written only after the store is published,
 * so an existing store alone is not mistaken for a completed migration when a
 * pilot build stored its own profiles first.
 */
data class LegacyProfilePaths(val source: String, val backup: String, val destination: String, val marker: String) {
    companion object {
        private const val SOURCE = "openscq30_lib.sqlite"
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
    IO,
    LEGACY_DATABASE,
    INVALID_LEGACY_RECORD,
    STORE_UNREADABLE,
    UNSUPPORTED_STORE_VERSION,
    INVALID_STORE_DATA,
    STORE_IO,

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
     * [imported] records whether the migration actually imported 1.x records or
     * only activated a store that already existed; a later merge can use this
     * instead of treating every marked store as fully imported.
     */
    data class Complete(val imported: Boolean) : LegacyMigrationMarkerState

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
internal const val LEGACY_MIGRATION_MARKER_VERSION = 1

@Serializable
private data class MigrationMarker(
    val schemaVersion: Int,
    // A marker written before the flag existed still parses as "not imported",
    // which makes a future merge re-check the 1.x data instead of assuming it.
    val imported: Boolean = false,
)

/**
 * Runs the shared 1.x profile migration once at application start.
 *
 * The migration itself is owned by the shared storage layer and already covers
 * source retention, atomic versioned activation and the retry rules. This class
 * adds the Android sequencing: one attempt at a time, an idempotent start, a
 * retry only after a typed failure, a marker written only after the store is
 * published and a state the pilot screen can render. It never touches the UI
 * thread.
 *
 * An existing `profiles.json` is not by itself a completed migration: a pilot
 * build may have saved its own profiles before the 1.x data was imported. The
 * marker records that the shared migration finished and whether it imported 1.x
 * records, and the marker is cross-checked against the store: a lost or
 * unreadable store behind a live marker is a typed cause instead of a silently
 * empty library. This branch calls the shared activation as it exists on the
 * base revision; the merge into a store that already held pilot data is the
 * follow-up once #273 publishes `merge_legacy_profiles`.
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
) {
    @Inject
    constructor(@ApplicationContext context: Context) : this(
        paths = LegacyProfilePaths.forAppDataDir(File(context.applicationInfo.dataDir)),
        dispatcher = Dispatchers.IO,
        migrate = ::migrateThroughBridge,
        sourceExists = { File(it.source).exists() },
        storeExists = { File(it.destination).exists() },
        backupExists = { File(it.backup).exists() },
        storeState = ::readStoreState,
        readMarker = ::readMarkerFile,
        writeMarker = ::writeMarkerFile,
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
     * reuse the same idempotent entry point. A successful attempt activates the
     * existing store instead of importing again.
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
            when (val marker = readMarker(paths)) {
                is LegacyMigrationMarkerState.Complete -> markerCompleted(marker)

                is LegacyMigrationMarkerState.Unsupported -> LegacyProfileMigrationState.Failed(
                    LegacyProfileMigrationFailure.MIGRATION_MARKER_UNSUPPORTED,
                )

                LegacyMigrationMarkerState.Invalid -> LegacyProfileMigrationState.Failed(
                    LegacyProfileMigrationFailure.MIGRATION_MARKER_INVALID,
                )

                LegacyMigrationMarkerState.Absent -> migrateUnmarked()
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
    private fun repairMissingStore(): LegacyProfileMigrationState {
        val result = migrate(paths).getOrElse { failure ->
            return LegacyProfileMigrationState.Failed(failure.asMigrationFailure())
        }
        try {
            writeMarker(paths, result == LegacyProfileMigrationResult.IMPORTED)
        } catch (cancellation: CancellationException) {
            throw cancellation
        } catch (_: Throwable) {
            return LegacyProfileMigrationState.Failed(
                LegacyProfileMigrationFailure.MIGRATION_MARKER_IO,
            )
        }
        return LegacyProfileMigrationState.Completed(result)
    }

    /** Runs the shared migration when no completed migration is marked yet. */
    private fun migrateUnmarked(): LegacyProfileMigrationState {
        if (!sourceExists(paths) && !storeExists(paths) && !backupExists(paths)) {
            // Fresh install: there is no 1.x database, no retained snapshot and
            // no published store. A retained snapshot or an existing store is a
            // retry the shared migration resumes.
            return LegacyProfileMigrationState.NotNeeded
        }
        val result = migrate(paths).getOrElse { failure ->
            return LegacyProfileMigrationState.Failed(failure.asMigrationFailure())
        }
        // The marker records whether the shared migration imported 1.x records or
        // only activated an existing store. It is written only after the whole
        // store is published, so a partial marker never marks a partial migration.
        try {
            writeMarker(paths, result == LegacyProfileMigrationResult.IMPORTED)
        } catch (cancellation: CancellationException) {
            throw cancellation
        } catch (_: Throwable) {
            return LegacyProfileMigrationState.Failed(
                LegacyProfileMigrationFailure.MIGRATION_MARKER_IO,
            )
        }
        return LegacyProfileMigrationState.Completed(result)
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
        )
    }
}

/** The typed failure carried by a migration attempt. */
private class LegacyProfileMigrationException(val failure: LegacyProfileMigrationFailure) : Exception()

/** The typed failure a migration attempt reports. */
internal fun legacyProfileMigrationFailure(failure: LegacyProfileMigrationFailure): Throwable =
    LegacyProfileMigrationException(failure)

/** The typed cause of a migration attempt, keeping a cause outside the vocabulary unexpected. */
internal fun Throwable.asMigrationFailure(): LegacyProfileMigrationFailure =
    (this as? LegacyProfileMigrationException)?.failure ?: LegacyProfileMigrationFailure.UNEXPECTED

/** Runs the exported migration and maps its typed result onto the client vocabulary. */
internal fun migrateThroughBridge(paths: LegacyProfilePaths): Result<LegacyProfileMigrationResult> = try {
    val outcome = migrateLegacyProfileStore(paths.source, paths.backup, paths.destination)
    Result.success(
        when (outcome) {
            ModularLegacyMigrationOutcome.IMPORTED -> LegacyProfileMigrationResult.IMPORTED
            ModularLegacyMigrationOutcome.ALREADY_ACTIVE -> LegacyProfileMigrationResult.ALREADY_ACTIVE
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

/** Reads the completed-migration marker written after the shared migration. */
internal fun readMarkerFile(paths: LegacyProfilePaths): LegacyMigrationMarkerState {
    val file = File(paths.marker)
    if (!file.exists()) return LegacyMigrationMarkerState.Absent
    return try {
        val marker = Json.decodeFromString<MigrationMarker>(file.readText())
        if (marker.schemaVersion == LEGACY_MIGRATION_MARKER_VERSION) {
            LegacyMigrationMarkerState.Complete(imported = marker.imported)
        } else {
            LegacyMigrationMarkerState.Unsupported(marker.schemaVersion)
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
}
