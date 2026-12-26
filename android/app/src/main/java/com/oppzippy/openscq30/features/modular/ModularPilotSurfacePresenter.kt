package com.oppzippy.openscq30.features.modular

import android.util.Log
import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import com.oppzippy.openscq30.features.phonelink.BluetoothAccess
import com.oppzippy.openscq30.features.phonelink.PhoneLinkConfirmedIdentity
import com.oppzippy.openscq30.features.phonelink.PhoneLinkControlGate
import com.oppzippy.openscq30.features.phonelink.PhoneLinkFreshness
import com.oppzippy.openscq30.features.phonelink.PhoneLinkGateReading
import com.oppzippy.openscq30.features.phonelink.PhoneLinkMonitor
import com.oppzippy.openscq30.features.soundcoredevice.service.DeviceService
import com.oppzippy.openscq30.features.soundcoredevice.service.LegacySurfaceOwnership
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
import kotlinx.coroutines.flow.StateFlow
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
    val viewRevision: Long = 0L,
)

/** Receives the surface projection of the one shared pilot state flow with its published revision. */
interface ModularPilotSurfaceSink {
    /** Returns false if ownership changed before all surfaces could be published. */
    suspend fun present(surface: ModularPilotSurface, revision: ModularPilotSurfaceRevision): Boolean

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
    private val retryDelayMillis: Long = RETRY_DELAY_MILLIS,
    private val legacyOwnership: StateFlow<LegacySurfaceOwnership.Snapshot> = DeviceService.systemSurfaceOwnership,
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
     * Guards the delivered pair, the pending pair and the retry job.
     *
     * The selection of what to publish, the sink delivery and the update of the delivered pair are one
     * critical section, so a retry can never publish an older pair after a newer one was delivered.
     */
    private val updates = Mutex()
    private var lastSequence = -1L
    private var lastOwnership: LegacySurfaceOwnership.Snapshot? = null
    private var lastLinkBlocked: Boolean? = null
    private val phoneLinkGate = PhoneLinkControlGate()
    private var pending: PendingRevision? = null
    private var retryJob: Job? = null

    private val readPilotState = { coordinator.pilotState.value }
    private val readLegacyOwnership = { legacyOwnership.value }

    private data class PendingRevision(
        val sequence: Long,
        val readState: () -> ModularPilotState,
        val readOwnership: () -> LegacySurfaceOwnership.Snapshot,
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
                    val observed = if (phoneLinkMonitor == null) {
                        combine(coordinator.pilotState, legacyOwnership) { _, _ -> Unit }
                    } else {
                        combine(coordinator.pilotState, legacyOwnership, phoneLinkMonitor.snapshot) { _, _, _ ->
                            Unit
                        }
                    }
                    observed.collect { present(readPilotState, readLegacyOwnership) }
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
    internal suspend fun present(state: ModularPilotState, legacyActive: Boolean = false) =
        present({ state }) { LegacySurfaceOwnership.Snapshot(held = legacyActive, generation = 0) }

    private suspend fun present(
        readState: () -> ModularPilotState,
        readOwnership: () -> LegacySurfaceOwnership.Snapshot,
    ) = updates.withLock {
        // A widget can have been initialized from a newer revision while this publication waited.
        val state = readState()
        // The coordinator's initial baseline is not a session event; stale surface state was reset above.
        if (state.sequence == 0L || state.sequence < (pending?.sequence ?: lastSequence)) {
            return@withLock
        }
        if (publishLocked(state, readOwnership())) {
            pending = null
        } else {
            pending = PendingRevision(state.sequence, readState, readOwnership)
            ensureRetryLoopLocked()
        }
    }

    /** Reports success only after this widget's first update has been requested. */
    internal suspend fun initializeWidget(
        publish: suspend (ModularPilotSurface, ModularPilotSurfaceRevision) -> Boolean,
        publishLegacy: suspend () -> Unit,
    ): Boolean = updates.withLock {
        val state = readPilotState()
        val surface = surfaceFor(state, updatePhoneLinkGate(state).blocked)
        if (legacyOwnership.value.held || surface is ModularPilotSurface.Inactive) {
            publishLegacy()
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

    private suspend fun publishLocked(state: ModularPilotState, ownership: LegacySurfaceOwnership.Snapshot): Boolean =
        publishLocked(state, ownership, force = false)

    private suspend fun publishLocked(
        state: ModularPilotState,
        ownership: LegacySurfaceOwnership.Snapshot,
        force: Boolean,
    ): Boolean {
        val linkBlocked = updatePhoneLinkGate(state).blocked
        if (!force && pending == null && state.sequence == lastSequence &&
            ownership == lastOwnership && linkBlocked == lastLinkBlocked
        ) {
            return true
        }
        val revision = ModularPilotSurfaceRevision(state.sequence, state.sessionToken, state.view.revision)
        val surface = if (ownership.held) ModularPilotSurface.Suppressed else surfaceFor(state, linkBlocked)
        if (!deliverLocked(surface, revision)) {
            return false
        }
        lastSequence = state.sequence
        lastOwnership = ownership
        lastLinkBlocked = linkBlocked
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
                identity = PhoneLinkConfirmedIdentity(state.sessionToken, state.view.revision),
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
        val surface = state.view.toSurface()
        if (surface is ModularPilotSurface.Ready && linkBlocked) {
            return surface.copy(writable = false)
        }
        return surface
    }

    /**
     * Re-delivers the current revision after a surface replaced its rendered state without a new revision.
     *
     * A closed-mode `DeviceService` calls this after it has posted its foreground notification, so the
     * notification and the widget return to the full projection (including the configured slots) without
     * opening a session or subscribing again. An inactive state is left to the regular flow.
     */
    fun refresh() {
        scope.launch {
            updates.withLock {
                val state = readPilotState()
                if (state.sequence == 0L || state.view.toSurface() is ModularPilotSurface.Inactive) {
                    return@withLock
                }
                if (publishLocked(state, readLegacyOwnership(), force = true)) {
                    pending = null
                } else {
                    pending = PendingRevision(state.sequence, readPilotState, readLegacyOwnership)
                    ensureRetryLoopLocked()
                }
            }
        }
    }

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
                    val entry = pending
                    if (entry != null) {
                        if (!publishLocked(entry.readState(), entry.readOwnership())) {
                            return@withLock false
                        }
                        pending = null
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
