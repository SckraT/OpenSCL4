package io.github.sckrat.openscl4.features.modular

import dagger.Binds
import dagger.Module
import dagger.hilt.InstallIn
import dagger.hilt.components.SingletonComponent
import io.github.sckrat.openscl4.features.migration.LegacyProfileMigration
import io.github.sckrat.openscl4.features.migration.LegacyProfileMigrationState
import io.github.sckrat.openscl4.lib.bindings.ModularProfileStoreException
import io.github.sckrat.openscl4.lib.bindings.ModularStoredPresetTarget
import io.github.sckrat.openscl4.lib.bindings.ModularWriteResult
import io.github.sckrat.openscl4.lib.bindings.storedQuickPresetIdentities
import io.github.sckrat.openscl4.lib.bindings.storedQuickPresetNames
import io.github.sckrat.openscl4.lib.bindings.storedQuickPresetsJson
import io.github.sckrat.openscl4.lib.wrapper.QuickPreset
import javax.inject.Inject
import javax.inject.Singleton
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.onStart
import kotlinx.coroutines.withContext
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json

/** Why the migrated preset library cannot be read. */
enum class StoredQuickPresetFailure {
    /** The store file does not exist yet. */
    MISSING,

    /** The store file exists but cannot be read. */
    UNREADABLE,

    /** The store carries a schema version this client does not know. */
    UNSUPPORTED_VERSION,

    /** The store carries invalid profile or preset data. */
    INVALID_DATA,

    /**
     * The 1.x import did not complete, so the store it published is not the
     * active migrated library even though the file exists.
     */
    MIGRATION_INCOMPLETE,

    /** The store could not be read for a reason outside the shared vocabulary. */
    UNEXPECTED,
}

/** One migrated preset name together with the persisted revision of its record. */
data class StoredQuickPresetIdentity(val name: String, val revision: Long)

/**
 * The stored record one displayed demo card was built for.
 *
 * The identity is fixed when the card is composed: the model of the library the list was read for, the
 * record name and its stored revision, and the session and connection generation the list was loaded
 * for. A callback of an older card keeps this identity, so the screen refuses it instead of applying a
 * record of another model, another session or another version.
 */
data class StoredQuickPresetTarget(
    val model: String,
    val name: String,
    val revision: Long,
    val sessionToken: ModularSessionToken?,
    val generation: Long,
)

/** The migrated quick preset identities of one model, or the typed reason they cannot be read. */
sealed interface StoredQuickPresetIdentities {
    /** The stored preset identities, in a stable order. */
    data class Available(val identities: List<StoredQuickPresetIdentity>) : StoredQuickPresetIdentities

    /** The store exists but cannot be read; callers report the cause instead of treating it as empty. */
    data class Failed(val failure: StoredQuickPresetFailure) : StoredQuickPresetIdentities
}

/** The migrated quick presets of one model, or the typed reason they cannot be read. */
sealed interface StoredQuickPresetNames {
    /** The stored preset names, in a stable order. */
    data class Available(val names: List<String>) : StoredQuickPresetNames

    /** The store exists but cannot be read; the screen reports the cause instead of an empty list. */
    data class Failed(val failure: StoredQuickPresetFailure) : StoredQuickPresetNames
}

/** The stored quick presets of one model, or why the library cannot be read. */
sealed interface StoredQuickPresetsState {
    data class Available(val presets: List<QuickPreset>) : StoredQuickPresetsState

    data class Failed(val failure: StoredQuickPresetFailure) : StoredQuickPresetsState
}

/**
 * The quick presets of the migrated 1.x profile store.
 *
 * A Room quick preset slot stores the device model and the preset name, so a slot
 * resolves by that pair. The bridge reconciles the 1.x model name
 * (`SoundcoreA3954`) with the public code the modular core publishes (`A3954`),
 * which keeps a stored slot valid before and after the shared migration starts
 * writing public codes.
 */
interface StoredQuickPresetLibrary {
    /**
     * Emits whenever the active profile store may have changed.
     *
     * The migration publishes the store at application start and the explicit
     * Retry publishes it after a failure; the screen reloads the preset list on
     * each of those events instead of caching an empty list from the first read.
     */
    val storeUpdates: Flow<Unit>

    /** Reads the migrated preset names of one model, or the typed reason they are unavailable. */
    suspend fun names(model: String): StoredQuickPresetNames

    /** Reads the migrated preset names with the persisted revision of each record. */
    suspend fun identities(model: String): StoredQuickPresetIdentities

    /** Reads the migrated quick presets with their stored 1.x fields of one model. */
    suspend fun presets(model: String): StoredQuickPresetsState

    /**
     * Applies one migrated preset through the session's modular session.
     *
     * [presetRevision] is the revision of the stored record the request was built from; the session
     * refuses the command when the record changed or was recreated since it was read.
     */
    suspend fun applyStoredQuickPreset(
        service: ModularDeviceService,
        model: String,
        name: String,
        presetRevision: Long,
        sessionToken: ModularSessionToken?,
        snapshotRevision: Long,
    ): SessionStoredPresetResult

    /** Saves the confirmed catalog fields as a stored preset of [name]. */
    suspend fun saveQuickPreset(
        service: ModularDeviceService,
        name: String,
        snapshotRevision: Long,
        sessionToken: ModularSessionToken,
    ): ModularWriteResult

    /** Sets the enabled flag of a field in the displayed [target]. */
    suspend fun setQuickPresetFieldEnabled(
        service: ModularDeviceService,
        target: ModularStoredPresetTarget,
        settingId: String,
        enabled: Boolean,
        snapshotRevision: Long,
        sessionToken: ModularSessionToken,
    ): ModularWriteResult

    /** Deletes the displayed version of [target]. */
    suspend fun deleteQuickPreset(
        service: ModularDeviceService,
        target: ModularStoredPresetTarget,
        snapshotRevision: Long,
        sessionToken: ModularSessionToken,
    ): ModularWriteResult
}

/** Reads the migrated profile store through the exported UniFFI bridge. */
@Singleton
class MigratedStoredQuickPresets internal constructor(
    private val storePath: String,
    private val dispatcher: CoroutineDispatcher,
    override val storeUpdates: Flow<Unit>,
    private val migrationState: () -> LegacyProfileMigrationState = {
        LegacyProfileMigrationState.NotStarted
    },
) : StoredQuickPresetLibrary {
    @Inject
    constructor(
        migration: LegacyProfileMigration,
    ) : this(
        storePath = migration.paths.destination,
        dispatcher = Dispatchers.IO,
        // The demo may be opened before the first-launch migration finishes and
        // the explicit Retry may publish the store after a failure; both events
        // make the screen reload the list.
        storeUpdates = migration.state
            .filter { state ->
                state is LegacyProfileMigrationState.Completed ||
                    state is LegacyProfileMigrationState.NotNeeded ||
                    state is LegacyProfileMigrationState.Failed
            }
            .map { }
            .onStart { emit(Unit) },
        migrationState = { migration.state.value },
    )

    override suspend fun names(model: String): StoredQuickPresetNames = withContext(dispatcher) {
        if (migrationState() is LegacyProfileMigrationState.Failed) {
            // The merge may already have published the store before recording the
            // completion failed. That is not a finished import: report the cause so
            // the screen keeps the migration failure and its Retry, instead of
            // presenting a half-recorded library as active.
            return@withContext StoredQuickPresetNames.Failed(
                StoredQuickPresetFailure.MIGRATION_INCOMPLETE,
            )
        }
        try {
            StoredQuickPresetNames.Available(storedQuickPresetNames(storePath, model))
        } catch (failure: ModularProfileStoreException) {
            StoredQuickPresetNames.Failed(failure.toStoreFailure())
        }
    }

    override suspend fun identities(model: String): StoredQuickPresetIdentities = withContext(dispatcher) {
        if (migrationState() is LegacyProfileMigrationState.Failed) {
            return@withContext StoredQuickPresetIdentities.Failed(
                StoredQuickPresetFailure.MIGRATION_INCOMPLETE,
            )
        }
        try {
            StoredQuickPresetIdentities.Available(
                storedQuickPresetIdentities(storePath, model).map { identity ->
                    StoredQuickPresetIdentity(identity.name, identity.revision.toLong())
                },
            )
        } catch (failure: ModularProfileStoreException) {
            StoredQuickPresetIdentities.Failed(failure.toStoreFailure())
        }
    }

    override suspend fun presets(model: String): StoredQuickPresetsState = withContext(dispatcher) {
        if (migrationState() is LegacyProfileMigrationState.Failed) {
            return@withContext StoredQuickPresetsState.Failed(
                StoredQuickPresetFailure.MIGRATION_INCOMPLETE,
            )
        }
        try {
            val json = storedQuickPresetsJson(storePath, model)
            StoredQuickPresetsState.Available(Json.decodeFromString<List<QuickPreset>>(json))
        } catch (failure: ModularProfileStoreException) {
            StoredQuickPresetsState.Failed(failure.toStoreFailure())
        } catch (_: SerializationException) {
            StoredQuickPresetsState.Failed(StoredQuickPresetFailure.INVALID_DATA)
        } catch (_: IllegalArgumentException) {
            StoredQuickPresetsState.Failed(StoredQuickPresetFailure.INVALID_DATA)
        }
    }

    override suspend fun applyStoredQuickPreset(
        service: ModularDeviceService,
        model: String,
        name: String,
        presetRevision: Long,
        sessionToken: ModularSessionToken?,
        snapshotRevision: Long,
    ): SessionStoredPresetResult = withContext(dispatcher) {
        service.applyStoredQuickPreset(
            store = storePath,
            model = model,
            name = name,
            presetRevision = presetRevision,
            snapshotRevision = snapshotRevision,
            sessionToken = sessionToken,
        )
            .toSessionStoredPresetResult()
    }

    override suspend fun saveQuickPreset(
        service: ModularDeviceService,
        name: String,
        snapshotRevision: Long,
        sessionToken: ModularSessionToken,
    ): ModularWriteResult = withContext(dispatcher) {
        service.saveQuickPreset(storePath, name, snapshotRevision, sessionToken)
    }

    override suspend fun setQuickPresetFieldEnabled(
        service: ModularDeviceService,
        target: ModularStoredPresetTarget,
        settingId: String,
        enabled: Boolean,
        snapshotRevision: Long,
        sessionToken: ModularSessionToken,
    ): ModularWriteResult = withContext(dispatcher) {
        service.setQuickPresetFieldEnabled(
            store = storePath,
            target = target,
            settingId = settingId,
            enabled = enabled,
            snapshotRevision = snapshotRevision,
            sessionToken = sessionToken,
        )
    }

    override suspend fun deleteQuickPreset(
        service: ModularDeviceService,
        target: ModularStoredPresetTarget,
        snapshotRevision: Long,
        sessionToken: ModularSessionToken,
    ): ModularWriteResult = withContext(dispatcher) {
        service.deleteQuickPreset(storePath, target, snapshotRevision, sessionToken)
    }
}

/** Maps every typed profile-store error of the bridge onto the client failure vocabulary. */
internal fun ModularProfileStoreException.toStoreFailure(): StoredQuickPresetFailure = when (this) {
    is ModularProfileStoreException.Missing -> StoredQuickPresetFailure.MISSING
    is ModularProfileStoreException.Unreadable -> StoredQuickPresetFailure.UNREADABLE
    is ModularProfileStoreException.UnsupportedVersion -> StoredQuickPresetFailure.UNSUPPORTED_VERSION
    is ModularProfileStoreException.InvalidData -> StoredQuickPresetFailure.INVALID_DATA
}

/** Binds the migrated profile store as the demo's preset library. */
@Module
@InstallIn(SingletonComponent::class)
abstract class StoredQuickPresetModule {
    @Binds
    @Singleton
    abstract fun bindStoredQuickPresetLibrary(storedQuickPresets: MigratedStoredQuickPresets): StoredQuickPresetLibrary
}
