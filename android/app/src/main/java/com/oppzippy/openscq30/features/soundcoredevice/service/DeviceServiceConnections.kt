package com.oppzippy.openscq30.features.soundcoredevice.service

import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import com.oppzippy.openscq30.features.modular.ModularPilotConnection
import com.oppzippy.openscq30.features.phonelink.canonicalMacAddress
import java.util.concurrent.atomic.AtomicLong
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/**
 * Tracks which saved target DeviceService is responsible for closing. The coordinator serializes
 * opening, recovery and release of the session. A pending service start can be superseded before
 * it reaches that queue, and a late surface disconnect cannot stop a newer service start.
 */
internal class DeviceServiceConnections(
    private val modular: AutoConnectCoordinator,
    private val scope: CoroutineScope,
) {
    private val lock = Any()
    private val closing = Mutex()
    private var latestSelection = 0L
    private var sessionSelection: Long? = null
    private var stopped = false
    private var pending: Selection? = null
    private var deferredSurfaceStop: SurfaceStop? = null

    /** In-process attribution only. The address never appears in surfaces or logs. */
    private val _modularTargetAddress = MutableStateFlow<String?>(null)
    val modularTargetAddress: StateFlow<String?> = _modularTargetAddress.asStateFlow()

    fun select(
        macAddress: String,
        fromSystemEvent: Boolean = false,
        systemObservation: Long? = null,
        widgetSequence: Long? = null,
        stopIfRefused: () -> Boolean = { false },
    ): Boolean {
        val address = canonicalMacAddress(macAddress)
        val request = synchronized(lock) {
            if (stopped) return false
            val previous = pending
            if (previous != null) {
                // An old disconnected projection cannot displace an already pending
                // selection while that selection has not published Connecting yet.
                if (widgetSequence != null) {
                    previous.stopIfRefused = stopIfRefused
                    return true
                }
                val sameTarget = previous.address == address
                val joinsManual =
                    !previous.fromSystemEvent && previous.widgetSequence == null && (fromSystemEvent || sameTarget)
                val joinsSystem = fromSystemEvent && sameTarget &&
                    (systemObservation ?: 0L) <= (previous.systemObservation ?: 0L)
                val promotesToManual =
                    !fromSystemEvent && previous.widgetSequence == null && sameTarget && !previous.submitted
                // A duplicate report for the owner can arrive before its queued Disconnect publishes Closed.
                val duplicatesOwner = fromSystemEvent && !sameTarget && address == _modularTargetAddress.value &&
                    modular.pilotState.value.view.connection !is ModularPilotConnection.Closed
                val staleSystemStart = fromSystemEvent && systemObservation != null &&
                    modular.systemOpenBlocked(address, systemObservation)
                if (joinsManual || joinsSystem || promotesToManual || duplicatesOwner || staleSystemStart) {
                    // Android delivered another start ID even though both starts share the attempt.
                    previous.stopIfRefused = stopIfRefused
                    if (!fromSystemEvent) {
                        previous.fromSystemEvent = false
                    }
                    return true
                }
            }
            latestSelection = nextSelection.incrementAndGet()
            val submission = Selection(
                latestSelection,
                address,
                fromSystemEvent,
                systemObservation,
                widgetSequence,
                stopIfRefused,
            )
            pending = submission
            submission
        }
        scope.launch {
            val systemStart = synchronized(lock) {
                if (pending !== request) return@launch
                request.submitted = true
                request.fromSystemEvent
            }
            modular.requestServiceStart(
                address,
                systemStart,
                request.systemObservation,
                request.widgetSequence,
            ) { allowed ->
                synchronized(lock) {
                    if (pending !== request) return@requestServiceStart false
                    pending = null
                    if (allowed) {
                        sessionSelection = request.id
                        deferredSurfaceStop = null
                        _modularTargetAddress.value = address
                    }
                }
                if (!allowed) finishRefusedStart(request)
                allowed
            }
        }
        return true
    }

    /** Android has assigned a new start ID even though this stale intent must not select a device. */
    fun ignoreStart(stopIfUnowned: () -> Boolean): Unit = synchronized(lock) {
        pending?.let {
            // If that genuine selection is refused later it must stop the latest Android start ID.
            it.stopIfRefused = stopIfUnowned
            return@synchronized
        }
        deferredSurfaceStop?.let {
            // A legitimate close may have been deferred only because this ignored start ID was pending.
            if (finishSurfaceStop(it)) return@synchronized
        }
        if (sessionSelection == null) stopIfUnowned()
    }

    private fun finishRefusedStart(request: Selection) {
        // The coordinator replies from its own scope. Android service lifecycle calls run on Main.
        scope.launch {
            synchronized(lock) {
                if (stopped || latestSelection != request.id || pending != null) return@synchronized
                deferredSurfaceStop?.let { close ->
                    deferredSurfaceStop = null
                    if (finishSurfaceStop(close)) return@synchronized
                }
                if (sessionSelection == null) request.stopIfRefused()
            }
        }
    }

    /** Captures the service's ownership before a surface asks the coordinator to close its session. */
    fun modularSelectionForSurfaceDisconnect(): Long? = synchronized(lock) {
        sessionSelection.takeIf { !stopped }
    }

    /** Accepts a delivered stop only while the same selection and coordinator close still own it. */
    fun stopAfterSurfaceDisconnect(
        expectedSelection: Long,
        closedSequence: Long,
        stopService: () -> Boolean,
    ): Boolean = synchronized(lock) {
        finishSurfaceStop(SurfaceStop(expectedSelection, closedSequence, stopService))
    }

    /** The caller holds [lock]. Only a newer admitted selection can replace this closed owner. */
    private fun finishSurfaceStop(close: SurfaceStop): Boolean {
        if (stopped || sessionSelection != close.selection) return false
        val state = modular.pilotState.value
        if (state.sequence != close.sequence || state.view.connection !is ModularPilotConnection.Closed) return false
        if (pending != null || !close.stopService()) {
            // Android can already have a newer start ID before delivering its onStartCommand.
            deferredSurfaceStop = close
            return false
        }
        deferredSurfaceStop = null
        // The coordinator released this session. A binding can keep the service alive after stopSelfResult,
        // so its next onStartCommand can still claim a new selection until teardown calls stop().
        sessionSelection = null
        _modularTargetAddress.value = null
        return true
    }

    /** Drops pending starts and returns after the coordinator releases this service's session. */
    suspend fun stop() {
        synchronized(lock) {
            stopped = true
            pending = null
            deferredSurfaceStop = null
        }
        closing.withLock {
            if (synchronized(lock) { sessionSelection != null }) {
                modular.disconnectSession()
                synchronized(lock) { sessionSelection = null }
            }
            _modularTargetAddress.value = null
        }
    }

    private class Selection(
        val id: Long,
        val address: String,
        var fromSystemEvent: Boolean,
        val systemObservation: Long?,
        val widgetSequence: Long?,
        var stopIfRefused: () -> Boolean,
    ) {
        var submitted = false
    }

    private class SurfaceStop(val selection: Long, val sequence: Long, val stopService: () -> Boolean)

    private companion object {
        val nextSelection = AtomicLong()
    }
}
