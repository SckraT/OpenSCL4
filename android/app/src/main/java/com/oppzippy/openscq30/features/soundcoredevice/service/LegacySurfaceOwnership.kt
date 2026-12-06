package com.oppzippy.openscq30.features.soundcoredevice.service

import androidx.annotation.MainThread
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow

/** A legacy service retains the shared surfaces until its last widget write completes. */
internal class LegacySurfaceOwnership {
    /** Each acquisition from idle gets a new generation, even if a collector misses the full cycle. */
    data class Snapshot(val held: Boolean, val generation: Long)

    private var owners = 0
    private val _state = MutableStateFlow(Snapshot(held = false, generation = 0))
    val state = _state.asStateFlow()

    @MainThread
    fun acquire() {
        owners += 1
        if (owners == 1) {
            _state.value = Snapshot(held = true, generation = _state.value.generation + 1)
        }
    }

    @MainThread
    suspend fun releaseAfter(cleanup: suspend () -> Unit) {
        try {
            cleanup()
        } finally {
            // A replacement service may have acquired the surfaces while cleanup was suspended.
            owners -= 1
            if (owners == 0) _state.value = _state.value.copy(held = false)
        }
    }
}
