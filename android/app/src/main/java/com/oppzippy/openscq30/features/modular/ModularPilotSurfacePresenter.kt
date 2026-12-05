package com.oppzippy.openscq30.features.modular

import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import java.util.concurrent.atomic.AtomicBoolean
import javax.inject.Inject
import javax.inject.Singleton
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/** Receives the surface projection of the one shared pilot state flow. */
interface ModularPilotSurfaceSink {
    suspend fun present(surface: ModularPilotSurface)
}

/**
 * The single consumer of [AutoConnectCoordinator.pilotView] for the pilot's system surfaces.
 *
 * Compose, the notification, the widget and the LDAC tile all read the same shared flow; this presenter
 * maps each revision once and hands it to the sink. It survives the screen: the session and its one native
 * subscription stay open after the pilot screen is left, so the system surfaces keep showing the confirmed
 * state. A revision of a replaced session is dropped by its generation, so a late event of the old session
 * can never change the surfaces of the new one.
 *
 * The presenter starts with the first pilot screen and never opens a session itself: opening and reopening
 * stay owned by the coordinator.
 */
@Singleton
class ModularPilotSurfacePresenter internal constructor(
    private val coordinator: AutoConnectCoordinator,
    private val sink: ModularPilotSurfaceSink,
    private val scope: CoroutineScope,
) {
    @Inject
    constructor(
        coordinator: AutoConnectCoordinator,
        sink: ModularPilotSurfaceSink,
    ) : this(coordinator, sink, CoroutineScope(SupervisorJob() + Dispatchers.Default))

    private val started = AtomicBoolean(false)
    private val updates = Mutex()
    private var lastGeneration = Long.MIN_VALUE

    /** Starts observing the shared flow once; every later pilot screen reuses the same observation. */
    fun ensureStarted() {
        if (!started.compareAndSet(false, true)) {
            return
        }
        scope.launch {
            coordinator.pilotView.collect { present(it) }
        }
    }

    /**
     * Presents one revision to the system surfaces.
     *
     * Revisions of a replaced session carry a lower generation and are dropped before they reach a
     * surface. The sink calls are serialized, so the widget, notification and tile always show the last
     * accepted revision in publication order.
     */
    internal suspend fun present(view: ModularPilotView) {
        if (view.generation < lastGeneration) {
            return
        }
        lastGeneration = view.generation
        val surface = view.toSurface()
        updates.withLock {
            sink.present(surface)
        }
    }
}
