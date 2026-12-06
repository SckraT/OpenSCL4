package com.oppzippy.openscq30.features.soundcoredevice.service

import androidx.annotation.MainThread
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow

/** A legacy service retains the shared surfaces until its last widget write completes. */
internal class LegacySurfaceOwnership {
    private var owners = 0
    private val _held = MutableStateFlow(false)
    val held = _held.asStateFlow()

    @MainThread
    fun acquire() {
        owners += 1
        _held.value = true
    }

    @MainThread
    suspend fun releaseAfter(cleanup: suspend () -> Unit) {
        try {
            cleanup()
        } finally {
            // A replacement service may have acquired the surfaces while cleanup was suspended.
            owners -= 1
            _held.value = owners > 0
        }
    }
}
