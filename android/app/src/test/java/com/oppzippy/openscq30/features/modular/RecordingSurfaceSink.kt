package com.oppzippy.openscq30.features.modular

import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import kotlinx.coroutines.CoroutineScope

/** Collects the surface revisions the presenter hands to the system surfaces. */
internal class RecordingSurfaceSink : ModularPilotSurfaceSink {
    val surfaces = mutableListOf<ModularPilotSurface>()
    val revisions = mutableListOf<ModularPilotSurfaceRevision>()

    /** The order of reset and present calls, so a test can prove the reset runs before any revision. */
    val events = mutableListOf<String>()
    var resetCount = 0
        private set

    override suspend fun present(surface: ModularPilotSurface, revision: ModularPilotSurfaceRevision) {
        events += "present"
        surfaces += surface
        revisions += revision
    }

    override suspend fun resetStaleSurfaces() {
        events += "reset"
        resetCount += 1
    }

    val sequences: List<Long>
        get() = revisions.map { it.sequence }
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
