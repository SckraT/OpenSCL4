package com.oppzippy.openscq30.features.modular

import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import kotlinx.coroutines.CoroutineScope

/** Collects the surface revisions the presenter hands to the system surfaces. */
internal class RecordingSurfaceSink : ModularPilotSurfaceSink {
    val surfaces = mutableListOf<ModularPilotSurface>()
    val sequences = mutableListOf<Long>()

    override suspend fun present(surface: ModularPilotSurface, sequence: Long) {
        surfaces += surface
        sequences += sequence
    }
}

/** A presenter with an observable sink and a caller-owned scope, for deterministic JVM tests. */
internal fun testPresenter(
    coordinator: AutoConnectCoordinator,
    scope: CoroutineScope,
    sink: RecordingSurfaceSink = RecordingSurfaceSink(),
    handoverDelayMillis: Long = 0L,
    retryDelayMillis: Long = 10L,
): ModularPilotSurfacePresenter = ModularPilotSurfacePresenter(
    coordinator = coordinator,
    sink = sink,
    scope = scope,
    logger = { _, _ -> },
    handoverDelayMillis = handoverDelayMillis,
    retryDelayMillis = retryDelayMillis,
)
