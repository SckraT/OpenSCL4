package com.oppzippy.openscq30.features.modular

/** A controllable migrated profile store for the pilot screen tests. */
internal class FakeStoredQuickPresetLibrary(
    var presetNames: List<String> = emptyList(),
    var result: ModularPilotStoredPresetResult = ModularPilotStoredPresetResult(
        outcome = ModularPilotWriteOutcome.AlreadyInState(snapshot().toPilotSnapshot()),
        omittedFields = 0,
    ),
) : StoredQuickPresetLibrary {
    /** The model and preset name of every application, in order. */
    val applied = mutableListOf<Pair<String, String>>()

    /** The failure `names` throws instead of returning the stored names. */
    var namesFailure: Exception? = null

    override suspend fun names(model: String): List<String> {
        namesFailure?.let { throw it }
        return presetNames
    }

    override suspend fun apply(
        service: ModularDeviceService,
        model: String,
        name: String,
        expectedSession: ModularSessionToken?,
    ): ModularPilotStoredPresetResult {
        applied += model to name
        return result
    }
}
