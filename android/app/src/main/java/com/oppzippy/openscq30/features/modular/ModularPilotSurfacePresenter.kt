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
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/** Receives the surface projection of the one shared pilot state flow with its monotonic revision. */
interface ModularPilotSurfaceSink {
    suspend fun present(surface: ModularPilotSurface, sequence: Long)
}

/**
 * The single consumer of [AutoConnectCoordinator.pilotState] for the pilot's system surfaces.
 *
 * Compose, the notification, the widget and the LDAC tile all read the same shared flow; this presenter
 * maps each revision once and hands it to the sink. It is started by the application process, not by the
 * pilot screen, so a session opened by an allowed OS event before the screen is reflected in the system
 * surfaces too. At process start it first publishes the inactive surface, so a Ready widget state cached by
 * the previous process cannot survive without a live session.
 *
 * A revision is dropped only when its monotonic surface sequence is older than the last successfully
 * delivered one, so a replaced session that restarts its own generation from one is still accepted as the
 * newest state. The delivered sequence moves only after the sink accepted the revision; a failed sink call is
 * retried with the same revision, and a newer revision supersedes a pending retry. While the legacy device
 * service runs, the presenter suppresses the modular surfaces: the legacy path owns the one device
 * notification, the widget state and the tile value until it stops, and then the current shared state is
 * presented after the legacy service finished its own final surface update.
 *
 * A failing collection restarts the collector after a short delay, so the surfaces cannot freeze.
 */
@Singleton
class ModularPilotSurfacePresenter internal constructor(
    private val coordinator: AutoConnectCoordinator,
    private val sink: ModularPilotSurfaceSink,
    private val scope: CoroutineScope,
    private val logger: (String, Throwable) -> Unit = { message, failure ->
        Log.w(TAG, message, failure)
    },
    private val handoverDelayMillis: Long = LEGACY_HANDOVER_DELAY_MILLIS,
    private val retryDelayMillis: Long = RETRY_DELAY_MILLIS,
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
    private var retryJob: Job? = null

    /** Starts observing the shared flow once for the whole process; later callers are no-ops. */
    fun ensureStarted() {
        if (!started.compareAndSet(false, true)) {
            return
        }
        scope.launch {
            // Stale surfaces of a previous process are replaced before the first shared revision.
            deliver(ModularPilotSurface.Inactive, sequence = 0)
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
     * newer because the sequence never restarts. A revision is marked delivered only after the sink
     * accepted it: a failing sink schedules a retry of the same revision, and a newer revision replaces the
     * pending one. The sink calls are serialized, so the widget, notification and tile always show the last
     * accepted revision in publication order.
     */
    internal suspend fun present(state: ModularPilotState, legacyActive: Boolean = false) {
        // The coordinator's initial baseline is not a session event; the startup reset above is the only
        // surface change before a real revision.
        if (state.sequence == 0L) {
            return
        }
        if (state.sequence < lastSequence) {
            return
        }
        if (state.sequence == lastSequence && legacyActive == lastLegacyActive) {
            return
        }
        val surface = if (legacyActive) {
            ModularPilotSurface.Suppressed
        } else {
            state.view.toSurface()
        }
        if (!legacyActive && lastLegacyActive == true) {
            // The legacy service sets `isRunning` to false before its final widget update and notification
            // cleanup; let that cleanup land before the modular surfaces take the same keys over.
            delay(handoverDelayMillis)
        }
        if (deliver(surface, state.sequence)) {
            lastSequence = maxOf(lastSequence, state.sequence)
            lastLegacyActive = legacyActive
        } else {
            scheduleRetry(state, legacyActive)
        }
    }

    /** Delivers one surface revision, returning whether the sink accepted it. */
    private suspend fun deliver(surface: ModularPilotSurface, sequence: Long): Boolean = updates.withLock {
        try {
            sink.present(surface, sequence)
            true
        } catch (cancellation: CancellationException) {
            throw cancellation
        } catch (failure: Exception) {
            logger("the pilot surface sink failed on $surface", failure)
            false
        }
    }

    private fun scheduleRetry(state: ModularPilotState, legacyActive: Boolean) {
        if (retryJob?.isActive == true) {
            return
        }
        val surface = if (legacyActive) {
            ModularPilotSurface.Suppressed
        } else {
            state.view.toSurface()
        }
        retryJob = scope.launch {
            delay(retryDelayMillis)
            // A newer revision already delivered makes the retried one stale.
            if (state.sequence <= lastSequence) {
                return@launch
            }
            if (deliver(surface, state.sequence)) {
                lastSequence = maxOf(lastSequence, state.sequence)
                lastLegacyActive = legacyActive
            } else {
                scheduleRetry(state, legacyActive)
            }
        }
    }

    private companion object {
        const val TAG = "ModularPilotSurface"

        /** The delay before a failed collection is restarted. */
        const val RESTART_DELAY_MILLIS = 500L

        /** The delay that lets the legacy service finish its final surface cleanup after it stops. */
        const val LEGACY_HANDOVER_DELAY_MILLIS = 250L

        /** The delay before a rejected surface revision is retried. */
        const val RETRY_DELAY_MILLIS = 100L
    }
}
