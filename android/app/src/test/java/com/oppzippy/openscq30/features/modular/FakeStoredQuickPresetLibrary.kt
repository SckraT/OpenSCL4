package com.oppzippy.openscq30.features.modular

import com.oppzippy.openscq30.lib.bindings.ModularStoredPresetTarget
import com.oppzippy.openscq30.lib.bindings.ModularWriteResult
import com.oppzippy.openscq30.lib.wrapper.QuickPreset
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow

/** A controllable migrated profile store for the pilot screen tests. */
internal class FakeStoredQuickPresetLibrary(
    var namesResult: StoredQuickPresetNames = StoredQuickPresetNames.Available(emptyList()),
    var identitiesResult: StoredQuickPresetIdentities? = null,
    var presetsResult: StoredQuickPresetsState = StoredQuickPresetsState.Available(emptyList()),
    var result: ModularPilotStoredPresetResult = ModularPilotStoredPresetResult(
        outcome = ModularPilotWriteOutcome.AlreadyInState(snapshot().toPilotSnapshot()),
        omittedFields = 0,
        presetRevision = DEFAULT_REVISION,
    ),
) : StoredQuickPresetLibrary {
    /** The model and preset name of every application, in order. */
    val applied = mutableListOf<Pair<String, String>>()

    /** The stored record revision every application requested, in order. */
    val appliedPresetRevisions = mutableListOf<Long>()

    /**
     * Replaces the immediate result of [apply] with a suspending action; when set it is called after
     * recording the application, so a test can gate one attempt and release it in any order.
     */
    var applyHandler: (suspend (model: String, name: String, presetRevision: Long) -> ModularPilotStoredPresetResult)? =
        null
    val saved = mutableListOf<String>()
    val fieldEdits = mutableListOf<Triple<String, String, Boolean>>()
    val deleted = mutableListOf<String>()
    var nextWriteResult: ModularWriteResult? = null
    var writeFailure: Exception? = null

    /** Replaces the immediate result of save, field edit and delete with a suspending action. */
    var writeHandler: (suspend () -> ModularWriteResult)? = null

    /** The expected revision of every application, in order. */
    val appliedSnapshotRevisions = mutableListOf<Long>()

    /** The failure `names` throws instead of returning [namesResult]. */
    var namesFailure: Exception? = null

    private val updates = MutableSharedFlow<Unit>(extraBufferCapacity = 8)
    override val storeUpdates: Flow<Unit> = updates

    /** Publishes a store change, as the application start or the explicit Retry does. */
    suspend fun emitStoreUpdate() = updates.emit(Unit)

    override suspend fun names(model: String): StoredQuickPresetNames {
        namesFailure?.let { throw it }
        return namesResult
    }

    /**
     * Replaces the immediate result of [identities] with a suspending action, so a test can gate two
     * reads of one model and let them finish in either order.
     */
    var identitiesHandler: (suspend (model: String) -> StoredQuickPresetIdentities)? = null

    override suspend fun identities(model: String): StoredQuickPresetIdentities {
        identitiesHandler?.let { return it(model) }
        identitiesResult?.let { return it }
        namesFailure?.let { throw it }
        return when (val names = namesResult) {
            is StoredQuickPresetNames.Available -> StoredQuickPresetIdentities.Available(
                names.names.map { name -> StoredQuickPresetIdentity(name, DEFAULT_REVISION) },
            )

            is StoredQuickPresetNames.Failed -> StoredQuickPresetIdentities.Failed(names.failure)
        }
    }

    /**
     * Replaces the immediate result of [presets] with a suspending action, so a test can gate two
     * reloads and let them finish in either order.
     */
    var presetsHandler: (suspend (model: String) -> StoredQuickPresetsState)? = null

    override suspend fun presets(model: String): StoredQuickPresetsState =
        presetsHandler?.invoke(model) ?: presetsResult

    override suspend fun applyStoredQuickPreset(
        service: ModularDeviceService,
        model: String,
        name: String,
        presetRevision: Long,
        sessionToken: ModularSessionToken?,
        snapshotRevision: Long,
    ): ModularPilotStoredPresetResult {
        applied += model to name
        appliedSnapshotRevisions += snapshotRevision
        appliedPresetRevisions += presetRevision
        return applyHandler?.invoke(model, name, presetRevision) ?: result
    }

    override suspend fun saveQuickPreset(
        service: ModularDeviceService,
        name: String,
        snapshotRevision: Long,
        sessionToken: ModularSessionToken,
    ): ModularWriteResult {
        writeFailure?.let { throw it }
        saved += name
        writeHandler?.let { return it() }
        return nextWriteResult ?: ModularWriteResult.Applied(snapshot())
    }

    override suspend fun setQuickPresetFieldEnabled(
        service: ModularDeviceService,
        target: ModularStoredPresetTarget,
        settingId: String,
        enabled: Boolean,
        snapshotRevision: Long,
        sessionToken: ModularSessionToken,
    ): ModularWriteResult {
        writeFailure?.let { throw it }
        fieldEdits += Triple(target.name, settingId, enabled)
        writeHandler?.let { return it() }
        return nextWriteResult ?: ModularWriteResult.Applied(snapshot())
    }

    override suspend fun deleteQuickPreset(
        service: ModularDeviceService,
        target: ModularStoredPresetTarget,
        snapshotRevision: Long,
        sessionToken: ModularSessionToken,
    ): ModularWriteResult {
        writeFailure?.let { throw it }
        deleted += target.name
        writeHandler?.let { return it() }
        return nextWriteResult ?: ModularWriteResult.Applied(snapshot())
    }

    private companion object {
        const val DEFAULT_REVISION = 1L
    }
}
