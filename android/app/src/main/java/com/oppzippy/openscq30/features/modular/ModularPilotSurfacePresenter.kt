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

/**
 * The published revision a surface renders.
 *
 * The sequence orders revisions across session replacements; the token is the session that published the
 * revision. An action is built from both, so it is bound to the snapshot the user saw.
 */
data class ModularPilotSurfaceRevision(val sequence: Long, val sessionToken: ModularSessionToken?)

/** Receives the surface projection of the one shared pilot state flow with its published revision. */
interface ModularPilotSurfaceSink {
    suspend fun present(surface: ModularPilotSurface, revision: ModularPilotSurfaceRevision)

    /** Clears stale modular surfaces of a previous process without touching the legacy widget state. */
    suspend fun resetStaleSurfaces()
}

/**
 * The single consumer of [AutoConnectCoordinator.pilotState] for the pilot's system surfaces.
 *
 * Compose, the notification, the widget and the LDAC tile all read the same shared flow; this presenter
 * maps each revision once and hands it to the sink. It is started by the application process, not by the
 * pilot screen, so a session opened by an allowed OS event before the screen is reflected in the system
 * surfaces too. At process start it clears only stale modular surface state, leaving the legacy widget's
 * paired-device state usable.
 *
 * A revision is dropped only when its monotonic surface sequence is older than the last successfully
 * delivered one. The delivered markers move only after the sink accepted the revision; a failed delivery
 * keeps the latest revision pending and retries it until it succeeds, a newer revision replaces the pending
 * one, and a change of the legacy owner re-publishes the pending revision with the new owner. A failing
 * collection restarts the collector after a short delay, so the surfaces cannot freeze.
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
    private var pending: PendingRevision? = null
    private var retryJob: Job? = null

    private data class PendingRevision(
        val revision: ModularPilotSurfaceRevision,
        val legacyActive: Boolean,
        val surface: ModularPilotSurface,
    )

    /** Starts observing the shared flow once for the whole process; later callers are no-ops. */
    fun ensureStarted() {
        if (!started.compareAndSet(false, true)) {
            return
        }
        scope.launch {
            updates.withLock {
                try {
                    sink.resetStaleSurfaces()
                } catch (cancellation: CancellationException) {
                    throw cancellation
                } catch (failure: Exception) {
                    logger("the pilot surface reset failed", failure)
                }
            }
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
     * Revisions older than the last delivered sequence are dropped. A revision is marked delivered only after
     * the sink accepted it: a failing sink keeps the latest revision pending and retries it, a newer revision
     * replaces the pending one, and a legacy-owner change on the same revision re-publishes it with the new
     * owner.
     */
    internal suspend fun present(state: ModularPilotState, legacyActive: Boolean = false) {
        // The coordinator's initial baseline is not a session event; stale surface state was reset above.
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
        val revision = ModularPilotSurfaceRevision(state.sequence, state.sessionToken)
        if (deliver(surface, revision)) {
            lastSequence = maxOf(lastSequence, state.sequence)
            lastLegacyActive = legacyActive
            pending = null
        } else {
            pending = PendingRevision(revision, legacyActive, surface)
            ensureRetryLoop()
        }
    }

    /** Delivers one surface revision, returning whether the sink accepted it. */
    private suspend fun deliver(surface: ModularPilotSurface, revision: ModularPilotSurfaceRevision): Boolean =
        updates.withLock {
            try {
                sink.present(surface, revision)
                true
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (failure: Exception) {
                logger("the pilot surface sink failed on $surface", failure)
                false
            }
        }

    /**
     * Retries the latest pending revision until it is delivered or replaced.
     *
     * The loop re-reads [pending] on every attempt, so a newer revision or a legacy-owner change replaces
     * the retried one instead of being lost, and an attempt of its own failure schedules the next attempt.
     */
    private fun ensureRetryLoop() {
        if (retryJob?.isActive == true) {
            return
        }
        retryJob = scope.launch {
            while (currentCoroutineContext().isActive) {
                delay(retryDelayMillis)
                val revision = pending ?: return@launch
                if (revision.revision.sequence <= lastSequence) {
                    pending = null
                    return@launch
                }
                if (deliver(revision.surface, revision.revision)) {
                    lastSequence = maxOf(lastSequence, revision.revision.sequence)
                    lastLegacyActive = revision.legacyActive
                    if (pending === revision) {
                        pending = null
                    }
                    return@launch
                }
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
