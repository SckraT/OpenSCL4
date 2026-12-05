package com.oppzippy.openscq30.features.modular

import android.util.Log
import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import com.oppzippy.openscq30.features.soundcoredevice.service.DeviceService
import java.util.concurrent.atomic.AtomicBoolean
import javax.inject.Inject
import javax.inject.Singleton
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/** Receives the surface projection of the one shared pilot state flow. */
interface ModularPilotSurfaceSink {
    suspend fun present(surface: ModularPilotSurface)
}

/**
 * The single consumer of [AutoConnectCoordinator.pilotState] for the pilot's system surfaces.
 *
 * Compose, the notification, the widget and the LDAC tile all read the same shared flow; this presenter
 * maps each revision once and hands it to the sink. It is started by the application process, not by the
 * pilot screen, so a session opened by an allowed OS event before the screen is reflected in the system
 * surfaces too. The session and its one native subscription stay open after the pilot screen is left.
 *
 * A revision is dropped only when its monotonic surface sequence is older than the last delivered one, so a
 * replaced session that restarts its own generation from one is still accepted as the newest state. While
 * the legacy device service runs, the presenter suppresses the modular surfaces: the legacy path owns the
 * one device notification, the widget state and the tile value until it stops, when the current shared state
 * is presented again.
 *
 * A failing sink or a failed collection does not freeze the surfaces: the sink call is isolated per revision
 * and the collector restarts after a short delay.
 */
@Singleton
class ModularPilotSurfacePresenter internal constructor(
    private val coordinator: AutoConnectCoordinator,
    private val sink: ModularPilotSurfaceSink,
    private val scope: CoroutineScope,
    private val logger: (String, Throwable) -> Unit = { message, failure ->
        Log.w(TAG, message, failure)
    },
) {
    @Inject
    constructor(
        coordinator: AutoConnectCoordinator,
        sink: ModularPilotSurfaceSink,
    ) : this(coordinator, sink, CoroutineScope(SupervisorJob() + Dispatchers.Default))

    private val started = AtomicBoolean(false)
    private val updates = Mutex()
    private var lastSequence = -1L
    private var lastLegacyActive: Boolean? = null

    /** Starts observing the shared flow once for the whole process; later callers are no-ops. */
    fun ensureStarted() {
        if (!started.compareAndSet(false, true)) {
            return
        }
        scope.launch {
            while (currentCoroutineContext().isActive) {
                try {
                    combine(coordinator.pilotState, DeviceService.isRunning) { state, legacy ->
                        state to legacy
                    }.collect { (state, legacyActive) -> present(state, legacyActive) }
                } catch (cancellation: CancellationException) {
                    throw cancellation
                } catch (failure: Exception) {
                    logger("the pilot surface collector failed, restarting it", failure)
                    delay(RESTART_DELAY_MILLIS)
                }
            }
        }
    }

    /**
     * Presents one shared revision to the system surfaces.
     *
     * Revisions older than the last delivered sequence are dropped; a revision of a replaced session is
     * newer because the sequence never restarts. The sink calls are serialized, so the widget, notification
     * and tile always show the last accepted revision in publication order. A sink failure is logged and
     * does not stop the collector.
     */
    internal suspend fun present(state: ModularPilotState, legacyActive: Boolean = false) {
        // The coordinator's initial baseline is not a session event; presenting it at process start would
        // overwrite the device surfaces the legacy path owns.
        if (state.sequence == 0L) {
            return
        }
        if (state.sequence < lastSequence) {
            return
        }
        if (state.sequence == lastSequence && legacyActive == lastLegacyActive) {
            return
        }
        lastSequence = maxOf(lastSequence, state.sequence)
        lastLegacyActive = legacyActive
        val surface = if (legacyActive) {
            ModularPilotSurface.Suppressed
        } else {
            state.view.toSurface()
        }
        updates.withLock {
            try {
                sink.present(surface)
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (failure: Exception) {
                logger("the pilot surface sink failed on $surface", failure)
            }
        }
    }

    private companion object {
        const val TAG = "ModularPilotSurface"

        /** The delay before a failed collection is restarted. */
        const val RESTART_DELAY_MILLIS = 500L
    }
}
