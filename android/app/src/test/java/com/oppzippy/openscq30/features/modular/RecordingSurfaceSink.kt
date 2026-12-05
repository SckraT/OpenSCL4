package com.oppzippy.openscq30.features.modular

import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import kotlinx.coroutines.CoroutineScope

/** Collects the surface revisions the presenter hands to the system surfaces. */
internal class RecordingSurfaceSink : ModularPilotSurfaceSink {
    val surfaces = mutableListOf<ModularPilotSurface>()

    override suspend fun present(surface: ModularPilotSurface) {
        surfaces += surface
    }
}

/** A presenter with an observable sink and a caller-owned scope, for deterministic JVM tests. */
internal fun testPresenter(
    coordinator: AutoConnectCoordinator,
    scope: CoroutineScope,
    sink: RecordingSurfaceSink = RecordingSurfaceSink(),
): ModularPilotSurfacePresenter = ModularPilotSurfacePresenter(coordinator, sink, scope) { _, _ -> }
