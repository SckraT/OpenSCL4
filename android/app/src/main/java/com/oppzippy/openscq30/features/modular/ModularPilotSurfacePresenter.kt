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
 * The delivered pair (surface sequence, owner) moves only after the sink accepted the revision. The pending
 * pair, the retry selection and the delivery are all decided under one lock: a failed revision stays the
 * latest pending one, a newer revision or a legacy-owner change replaces it, and a retry always publishes
 * the pair that is current when it takes the lock. A late retry therefore cannot overwrite a newer
 * delivered revision or a newer owner of the same revision. A failing collection restarts the collector
 * after a short delay, so the surfaces cannot freeze.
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

    /**
     * Guards the delivered pair, the pending pair and the retry job.
     *
     * The selection of what to publish, the sink delivery and the update of the delivered pair are one
     * critical section, so a retry can never publish an older pair after a newer one was delivered.
     */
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
     * Revisions older than the delivered pair are dropped. The delivered pair moves only after the sink
     * accepted the revision: a failing sink keeps the revision as the latest pending pair, a newer revision
     * or owner replaces it, and the retry loop publishes the pair that is current when it takes the lock.
     */
    internal suspend fun present(state: ModularPilotState, legacyActive: Boolean = false) {
        updates.withLock {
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
                // The legacy service sets `isRunning` to false before its final widget update and
                // notification cleanup; let that cleanup land before the modular surfaces take the same
                // keys over.
                delay(handoverDelayMillis)
            }
            val revision = ModularPilotSurfaceRevision(state.sequence, state.sessionToken)
            if (deliverLocked(surface, revision)) {
                markDeliveredLocked(revision, legacyActive)
                pending = null
            } else {
                pending = PendingRevision(revision, legacyActive, surface)
                ensureRetryLoopLocked()
            }
        }
    }

    /** Delivers one surface revision; the caller holds [updates]. */
    private suspend fun deliverLocked(surface: ModularPilotSurface, revision: ModularPilotSurfaceRevision): Boolean =
        try {
            sink.present(surface, revision)
            true
        } catch (cancellation: CancellationException) {
            throw cancellation
        } catch (failure: Exception) {
            logger("the pilot surface sink failed on $surface", failure)
            false
        }

    private fun markDeliveredLocked(revision: ModularPilotSurfaceRevision, legacyActive: Boolean) {
        lastSequence = revision.sequence
        lastLegacyActive = legacyActive
    }

    /** Returns true when [entry] is no longer current, either because it was delivered or superseded. */
    private fun isDeliveredLocked(entry: PendingRevision): Boolean = entry.revision.sequence < lastSequence ||
        (entry.revision.sequence == lastSequence && entry.legacyActive == lastLegacyActive)

    /**
     * Retries the latest pending pair until it is delivered or replaced.
     *
     * The loop re-reads [pending] under the same lock as the delivery, so a newer revision or owner
     * replaces the retried pair instead of being lost, a retry that already published its pair is not
     * repeated, and a failed retry schedules the next attempt.
     */
    private fun ensureRetryLoopLocked() {
        if (retryJob?.isActive == true) {
            return
        }
        retryJob = scope.launch {
            while (currentCoroutineContext().isActive) {
                delay(retryDelayMillis)
                val done = updates.withLock {
                    val entry = pending ?: return@withLock true
                    when {
                        isDeliveredLocked(entry) -> {
                            pending = null
                            true
                        }

                        deliverLocked(entry.surface, entry.revision) -> {
                            markDeliveredLocked(entry.revision, entry.legacyActive)
                            pending = null
                            true
                        }

                        // The pair is still current and the sink rejected it: keep it pending and retry.
                        else -> false
                    }
                }
                if (done) {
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
