package com.oppzippy.openscq30.features.modular

import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow

/** A controllable migrated profile store for the pilot screen tests. */
internal class FakeStoredQuickPresetLibrary(
    var namesResult: StoredQuickPresetNames = StoredQuickPresetNames.Available(emptyList()),
    var result: ModularPilotStoredPresetResult = ModularPilotStoredPresetResult(
        outcome = ModularPilotWriteOutcome.AlreadyInState(snapshot().toPilotSnapshot()),
        omittedFields = 0,
    ),
) : StoredQuickPresetLibrary {
    /** The model and preset name of every application, in order. */
    val applied = mutableListOf<Pair<String, String>>()

    /** The expected revision of every application, in order. */
    val appliedRevisions = mutableListOf<Long>()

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

    override suspend fun apply(
        service: ModularDeviceService,
        model: String,
        name: String,
        expectedSession: ModularSessionToken?,
        expectedRevision: Long,
    ): ModularPilotStoredPresetResult {
        applied += model to name
        appliedRevisions += expectedRevision
        return result
    }
}
