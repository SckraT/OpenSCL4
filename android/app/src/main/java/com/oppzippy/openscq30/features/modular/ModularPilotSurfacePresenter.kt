package com.oppzippy.openscq30.features.modular

import android.util.Log
import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import com.oppzippy.openscq30.features.phonelink.BluetoothAccess
import com.oppzippy.openscq30.features.phonelink.PhoneLinkControlGate
import com.oppzippy.openscq30.features.phonelink.PhoneLinkFreshness
import com.oppzippy.openscq30.features.phonelink.PhoneLinkGateReading
import com.oppzippy.openscq30.features.phonelink.PhoneLinkMonitor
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
data class ModularPilotSurfaceRevision(
    val sequence: Long,
    val sessionToken: ModularSessionToken?,
    /** The session revision of the snapshot; a system-surface write is bound to it as well as the token. */
    val snapshotRevision: Long = 0L,
)

/** Receives the surface projection of the one shared pilot state flow with its published revision. */
interface ModularPilotSurfaceSink {
    /** Returns false if the revision could not be published to all surfaces. */
    suspend fun present(surface: ModularPilotSurface, revision: ModularPilotSurfaceRevision): Boolean

    /** Clears stale surfaces of a previous process while retaining widget configuration. */
    suspend fun resetStaleSurfaces()
}

/**
 * The single consumer of [AutoConnectCoordinator.pilotState] for the pilot's system surfaces.
 *
 * Compose, the notification, the widget and the LDAC tile all read the same shared flow; this presenter
 * maps each revision once and hands it to the sink. It is started by the application process, not by the
 * pilot screen, so a session opened by an allowed OS event before the screen is reflected in the system
 * surfaces too. It resets stale projections at process start.
 *
 * Delivery and retries share one lock. A failing revision stays pending until delivered or replaced
 * by a newer revision. A failing collection restarts after a short delay.
 */
@Singleton
class ModularPilotSurfacePresenter internal constructor(
    private val coordinator: AutoConnectCoordinator,
    private val sink: ModularPilotSurfaceSink,
    private val scope: CoroutineScope,
    private val logger: (String, Throwable) -> Unit = { message, failure ->
        Log.w(TAG, message, failure)
    },
    private val retryDelayMillis: Long = RETRY_DELAY_MILLIS,
    private val phoneLinkMonitor: PhoneLinkMonitor? = null,
) {
    @Inject
    constructor(
        coordinator: AutoConnectCoordinator,
        sink: ModularPilotSurfaceSink,
        phoneLinkMonitor: PhoneLinkMonitor,
    ) : this(
        coordinator,
        sink,
        CoroutineScope(SupervisorJob() + Dispatchers.Default),
        phoneLinkMonitor = phoneLinkMonitor,
    )

    private val started = AtomicBoolean(false)

    /**
     * Guards the delivered revision, the pending revision and the retry job.
     *
     * The selection of what to publish, the sink delivery and the update of the delivered revision are one
     * critical section, so a retry can never publish an older revision after a newer one was delivered.
     */
    private val updates = Mutex()
    private var lastSequence = -1L
    private var lastLinkBlocked: Boolean? = null
    private val phoneLinkGate = PhoneLinkControlGate()
    private var pending: PendingRevision? = null
    private var retryJob: Job? = null
    private var resetPending = false

    private val readPilotState = { coordinator.pilotState.value }

    private data class PendingRevision(val sequence: Long, val readState: () -> ModularPilotState)

    /** Starts observing the shared flow once for the whole process; later callers are no-ops. */
    fun ensureStarted() {
        if (!started.compareAndSet(false, true)) {
            return
        }
        scope.launch {
            updates.withLock {
                resetPending = !resetLocked()
                if (resetPending) ensureRetryLoopLocked()
            }
            while (currentCoroutineContext().isActive) {
                try {
                    val monitor = phoneLinkMonitor
                    if (monitor == null) {
                        coordinator.pilotState.collect { present(readPilotState) }
                    } else {
                        combine(coordinator.pilotState, monitor.snapshot) { _, _ -> Unit }
                            .collect { present(readPilotState) }
                    }
                } catch (cancellation: CancellationException) {
                    throw cancellation
                } catch (failure: Exception) {
                    logger("the pilot surface collector failed, restarting it", failure)
                    delay(RESTART_DELAY_MILLIS)
                }
            }
        }
    }

    /** Presents one shared revision to the system surfaces. */
    internal suspend fun present(state: ModularPilotState) = present { state }

    private suspend fun present(readState: () -> ModularPilotState) = updates.withLock {
        // A widget can have been initialized from a newer revision while this publication waited.
        val state = readState()
        // The coordinator's initial baseline is not a session event; stale surface state was reset above.
        if (state.sequence == 0L || state.sequence < (pending?.sequence ?: lastSequence)) {
            return@withLock
        }
        if (publishLocked(state)) {
            pending = null
        } else {
            pending = PendingRevision(state.sequence, readState)
            ensureRetryLoopLocked()
        }
    }

    /** Reports success only after this widget's first update has been requested. */
    internal suspend fun initializeWidget(
        publish: suspend (ModularPilotSurface, ModularPilotSurfaceRevision) -> Boolean,
        publishDisconnected: suspend (Long) -> Unit,
    ): Boolean = updates.withLock {
        val state = readPilotState()
        val surface = surfaceFor(state, updatePhoneLinkGate(state).blocked)
        if (surface is ModularPilotSurface.Inactive) {
            publishDisconnected(state.sequence)
            return@withLock true
        }
        val revision = ModularPilotSurfaceRevision(state.sequence, state.sessionToken, state.view.revision)
        deliverLocked(surface, revision, publish)
    }

    /** Delivers one surface revision; the caller holds [updates]. */
    private suspend fun deliverLocked(
        surface: ModularPilotSurface,
        revision: ModularPilotSurfaceRevision,
        publish: suspend (ModularPilotSurface, ModularPilotSurfaceRevision) -> Boolean = sink::present,
    ): Boolean = try {
        publish(surface, revision)
    } catch (cancellation: CancellationException) {
        throw cancellation
    } catch (failure: Exception) {
        logger("the pilot surface sink failed on $surface", failure)
        false
    }

    private suspend fun publishLocked(state: ModularPilotState, force: Boolean = false): Boolean {
        val linkBlocked = updatePhoneLinkGate(state).blocked
        if (!force && pending == null && state.sequence == lastSequence && linkBlocked == lastLinkBlocked) {
            return true
        }
        val revision = ModularPilotSurfaceRevision(state.sequence, state.sessionToken, state.view.revision)
        val surface = surfaceFor(state, linkBlocked)
        if (!deliverLocked(surface, revision)) {
            return false
        }
        lastSequence = state.sequence
        lastLinkBlocked = linkBlocked
        // A newly delivered projection also replaced the stale widget/tile state.
        resetPending = false
        return true
    }

    /**
     * Whether the shared surface gate currently blocks control for the displayed state.
     *
     * A system-surface write action asks the same gate that made the surface read-only, so a stale
     * pending intent of a lost phone link cannot reach the session either.
     */
    suspend fun isControlBlocked(): Boolean = updates.withLock {
        updatePhoneLinkGate(readPilotState()).blocked
    }

    /**
     * The shared surface gate reading for the displayed state, with the Bluetooth access it observed.
     *
     * A caller that must word a refusal asks the same gate as [isControlBlocked], so a lost link, a
     * returned link waiting for a fresh confirmed state and an unobservable radio stay distinct
     * without opening a second gate or a second read.
     */
    internal suspend fun controlGateReading(): PhoneLinkGateReading = updates.withLock {
        updatePhoneLinkGateReading(readPilotState())
    }

    private fun updatePhoneLinkGate(state: ModularPilotState): PhoneLinkFreshness =
        updatePhoneLinkGateReading(state).freshness

    private fun updatePhoneLinkGateReading(state: ModularPilotState): PhoneLinkGateReading {
        val monitor = phoneLinkMonitor
            ?: return PhoneLinkGateReading(
                freshness = PhoneLinkFreshness(blocked = false, needsFreshSync = false),
                access = BluetoothAccess.Unknown,
            )
        val signals = monitor.snapshot.value
        val ready = state.view.connection is ModularPilotConnection.Ready
        return PhoneLinkGateReading(
            freshness = phoneLinkGate.update(
                signals = signals,
                address = coordinator.activeTargetAddress(),
                liveSession = ready,
                sessionToken = state.sessionToken,
                ready = ready,
            ),
            access = signals.access,
        )
    }

    /**
     * The surfaces keep the last confirmed Ready snapshot while the phone's
     * Bluetooth link is gone, but it is no longer writable: widgets, tiles and
     * notification preset buttons must not offer actions on a dead link.
     */
    private fun surfaceFor(state: ModularPilotState, linkBlocked: Boolean): ModularPilotSurface {
        val surface = state.toSurface()
        if (surface is ModularPilotSurface.Ready && linkBlocked) {
            return surface.copy(writable = false)
        }
        return surface
    }

    /**
     * Re-delivers the current revision after a surface replaced its rendered state without a new revision.
     *
     * `DeviceService` calls this after it has posted its foreground notification, so the
     * notification and the widget return to the full projection (including the configured slots) without
     * opening a session or subscribing again. An inactive state is left to the regular flow.
     */
    fun refresh() {
        scope.launch {
            updates.withLock {
                val state = readPilotState()
                if (state.sequence == 0L || state.toSurface() is ModularPilotSurface.Inactive) {
                    return@withLock
                }
                if (publishLocked(state, force = true)) {
                    pending = null
                } else {
                    pending = PendingRevision(state.sequence, readPilotState)
                    ensureRetryLoopLocked()
                }
            }
        }
    }

    /** Reset failures must retry even when the coordinator stays at its initial sequence zero. */
    private suspend fun resetLocked(): Boolean = try {
        sink.resetStaleSurfaces()
        true
    } catch (cancellation: CancellationException) {
        throw cancellation
    } catch (failure: Exception) {
        logger("the pilot surface reset failed", failure)
        false
    }

    /** Retries the latest pending revision or cold-start reset until it is delivered or replaced. */
    private fun ensureRetryLoopLocked() {
        if (retryJob?.isActive == true) {
            return
        }
        retryJob = scope.launch {
            while (currentCoroutineContext().isActive) {
                delay(retryDelayMillis)
                val done = updates.withLock {
                    val entry = pending
                    if (entry != null) {
                        if (!publishLocked(entry.readState())) {
                            return@withLock false
                        }
                        pending = null
                    }
                    if (resetPending) {
                        val state = readPilotState()
                        // Do not reset a newly opened session after its widget was initialized. Read
                        // the current state under the same lock used by normal publication.
                        if (state.sequence != 0L) {
                            if (!publishLocked(state, force = true)) return@withLock false
                        } else {
                            if (!resetLocked()) return@withLock false
                            resetPending = false
                        }
                    }
                    // A publication woken by unlock must be able to schedule its own retry.
                    retryJob = null
                    true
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

        /** The delay before a rejected surface revision is retried. */
        const val RETRY_DELAY_MILLIS = 100L
    }
}
