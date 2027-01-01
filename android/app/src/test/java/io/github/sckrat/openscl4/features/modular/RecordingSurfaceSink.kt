package io.github.sckrat.openscl4.features.modular

import io.github.sckrat.openscl4.features.autoconnect.AutoConnectCoordinator
import kotlinx.coroutines.CoroutineScope

/** Collects the surface revisions the presenter hands to the system surfaces. */
internal class RecordingSurfaceSink : DeviceSurfaceSink {
    val surfaces = mutableListOf<DeviceSurface>()
    val revisions = mutableListOf<DeviceSurfaceRevision>()

    /** The order of reset and present calls, so a test can prove the reset runs before any revision. */
    val events = mutableListOf<String>()
    var resetCount = 0
        private set

    override suspend fun present(surface: DeviceSurface, revision: DeviceSurfaceRevision): Boolean {
        events += "present"
        surfaces += surface
        revisions += revision
        return true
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
    retryDelayMillis: Long = 10L,
): DeviceSurfacePresenter = DeviceSurfacePresenter(
    coordinator = coordinator,
    sink = sink,
    scope = scope,
    logger = { _, _ -> },
    retryDelayMillis = retryDelayMillis,
)
