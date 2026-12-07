package com.oppzippy.openscq30.features.modular

import com.oppzippy.openscq30.features.migration.LegacyProfileMigration
import com.oppzippy.openscq30.lib.bindings.storedQuickPresetNames
import dagger.Binds
import dagger.Module
import dagger.hilt.InstallIn
import dagger.hilt.components.SingletonComponent
import javax.inject.Inject
import javax.inject.Singleton
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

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
    /** Names of the migrated presets for one model, in a stable order. */
    suspend fun names(model: String): List<String>

    /** Applies one migrated preset through the pilot's modular session. */
    suspend fun apply(
        service: ModularDeviceService,
        model: String,
        name: String,
        expectedSession: ModularSessionToken?,
    ): ModularPilotStoredPresetResult
}

/** Reads the migrated profile store through the exported UniFFI bridge. */
@Singleton
class MigratedStoredQuickPresets internal constructor(
    private val storePath: String,
    private val dispatcher: CoroutineDispatcher,
) : StoredQuickPresetLibrary {
    @Inject
    constructor(migration: LegacyProfileMigration) : this(
        storePath = migration.paths.destination,
        dispatcher = Dispatchers.IO,
    )

    override suspend fun names(model: String): List<String> = withContext(dispatcher) {
        storedQuickPresetNames(storePath, model)
    }

    override suspend fun apply(
        service: ModularDeviceService,
        model: String,
        name: String,
        expectedSession: ModularSessionToken?,
    ): ModularPilotStoredPresetResult = withContext(dispatcher) {
        service.applyStoredQuickPreset(storePath, model, name, expectedSession = expectedSession)
            .toPilotStoredPresetResult()
    }
}

/** Binds the migrated profile store as the pilot's preset library. */
@Module
@InstallIn(SingletonComponent::class)
abstract class StoredQuickPresetModule {
    @Binds
    @Singleton
    abstract fun bindStoredQuickPresetLibrary(storedQuickPresets: MigratedStoredQuickPresets): StoredQuickPresetLibrary
}
