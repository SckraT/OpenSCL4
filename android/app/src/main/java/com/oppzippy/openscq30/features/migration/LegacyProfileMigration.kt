package com.oppzippy.openscq30.features.migration

import android.content.Context
import com.oppzippy.openscq30.lib.bindings.ModularLegacyMigrationException
import com.oppzippy.openscq30.lib.bindings.ModularLegacyMigrationOutcome
import com.oppzippy.openscq30.lib.bindings.migrateLegacyProfileStore
import dagger.hilt.android.qualifiers.ApplicationContext
import java.io.File
import javax.inject.Inject
import javax.inject.Singleton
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

/**
 * Paths of the 1.x data the Android client migrates.
 *
 * The 1.x client kept its profiles, quick presets and saved devices in
 * `openscq30_lib.sqlite` in the application data directory. The migration keeps a
 * retained snapshot beside it and publishes the versioned profile store the
 * modular pilot reads.
 */
data class LegacyProfilePaths(val source: String, val backup: String, val destination: String) {
    companion object {
        private const val SOURCE = "openscq30_lib.sqlite"
        private const val BACKUP = "legacy-profiles.sqlite"
        private const val DESTINATION = "profiles.json"

        /** Paths below the application data directory the 1.x database lives in. */
        fun forAppDataDir(dataDir: File): LegacyProfilePaths = LegacyProfilePaths(
            source = File(dataDir, SOURCE).path,
            backup = File(dataDir, BACKUP).path,
            destination = File(dataDir, DESTINATION).path,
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

/**
 * Runs the shared 1.x profile migration once at application start.
 *
 * The migration itself is owned by the shared storage layer and already covers
 * source retention, atomic versioned activation and the retry rules. This class
 * only sequences it for the Android process: one attempt at a time, an
 * idempotent start, a retry only after a typed failure and a state the pilot
 * screen can render. It never touches the UI thread.
 */
@Singleton
class LegacyProfileMigration private constructor(
    val paths: LegacyProfilePaths,
    private val dispatcher: CoroutineDispatcher,
    private val migrate: (LegacyProfilePaths) -> Result<LegacyProfileMigrationResult>,
    private val sourceExists: (LegacyProfilePaths) -> Boolean,
    private val storeExists: (LegacyProfilePaths) -> Boolean,
) {
    @Inject
    constructor(@ApplicationContext context: Context) : this(
        paths = LegacyProfilePaths.forAppDataDir(File(context.applicationInfo.dataDir)),
        dispatcher = Dispatchers.IO,
        migrate = ::migrateThroughBridge,
        sourceExists = { File(it.source).exists() },
        storeExists = { File(it.destination).exists() },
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
        val state = if (!sourceExists(paths) && !storeExists(paths)) {
            // Fresh install: there is no 1.x database and no published store.
            LegacyProfileMigrationState.NotNeeded
        } else {
            migrate(paths).fold(
                onSuccess = { LegacyProfileMigrationState.Completed(it) },
                onFailure = { failure ->
                    LegacyProfileMigrationState.Failed(
                        (failure as? LegacyProfileMigrationException)?.failure
                            ?: LegacyProfileMigrationFailure.IO,
                    )
                },
            )
        }
        _state.value = state
        state
    }

    /** Builds a migration over controlled paths and a controlled shared migration for tests. */
    companion object {
        internal fun forTest(
            paths: LegacyProfilePaths,
            dispatcher: CoroutineDispatcher,
            migrate: (LegacyProfilePaths) -> Result<LegacyProfileMigrationResult>,
            sourceExists: (LegacyProfilePaths) -> Boolean,
            storeExists: (LegacyProfilePaths) -> Boolean,
        ): LegacyProfileMigration = LegacyProfileMigration(
            paths = paths,
            dispatcher = dispatcher,
            migrate = migrate,
            sourceExists = sourceExists,
            storeExists = storeExists,
        )
    }
}

/** The typed failure carried by a migration attempt. */
private class LegacyProfileMigrationException(val failure: LegacyProfileMigrationFailure) : Exception()

/** The typed failure a migration attempt reports. */
internal fun legacyProfileMigrationFailure(failure: LegacyProfileMigrationFailure): Throwable =
    LegacyProfileMigrationException(failure)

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
