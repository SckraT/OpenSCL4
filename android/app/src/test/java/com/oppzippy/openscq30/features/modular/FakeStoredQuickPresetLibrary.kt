package com.oppzippy.openscq30.features.modular

import com.oppzippy.openscq30.lib.bindings.ModularWriteResult
import com.oppzippy.openscq30.lib.wrapper.QuickPreset
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow

/** A controllable migrated profile store for the pilot screen tests. */
internal class FakeStoredQuickPresetLibrary(
    var namesResult: StoredQuickPresetNames = StoredQuickPresetNames.Available(emptyList()),
    var presetsResult: StoredQuickPresetsState = StoredQuickPresetsState.Available(emptyList()),
    var result: ModularPilotStoredPresetResult = ModularPilotStoredPresetResult(
        outcome = ModularPilotWriteOutcome.AlreadyInState(snapshot().toPilotSnapshot()),
        omittedFields = 0,
    ),
) : StoredQuickPresetLibrary {
    /** The model and preset name of every application, in order. */
    val applied = mutableListOf<Pair<String, String>>()
    val saved = mutableListOf<String>()
    val toggled = mutableListOf<Triple<String, String, Boolean>>()
    val deleted = mutableListOf<String>()
    var nextWriteResult: ModularWriteResult? = null
    var writeFailure: Exception? = null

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

    override suspend fun presets(model: String): StoredQuickPresetsState = presetsResult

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

    override suspend fun save(
        service: ModularDeviceService,
        name: String,
        expectedRevision: Long,
        expectedSession: ModularSessionToken,
    ): ModularWriteResult {
        writeFailure?.let { throw it }
        saved += name
        return nextWriteResult ?: ModularWriteResult.Applied(snapshot())
    }

    override suspend fun toggleField(
        service: ModularDeviceService,
        model: String,
        name: String,
        settingId: String,
        enabled: Boolean,
        expectedRevision: Long,
        expectedSession: ModularSessionToken,
    ): ModularWriteResult {
        writeFailure?.let { throw it }
        toggled += Triple(name, settingId, enabled)
        return nextWriteResult ?: ModularWriteResult.Applied(snapshot())
    }

    override suspend fun delete(
        service: ModularDeviceService,
        model: String,
        name: String,
        expectedRevision: Long,
        expectedSession: ModularSessionToken,
    ): ModularWriteResult {
        writeFailure?.let { throw it }
        deleted += name
        return nextWriteResult ?: ModularWriteResult.Applied(snapshot())
    }
}
