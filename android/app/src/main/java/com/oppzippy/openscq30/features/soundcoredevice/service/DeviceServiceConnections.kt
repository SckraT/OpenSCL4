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

    fun select(macAddress: String, fromSystemEvent: Boolean = false, stopIfRefused: () -> Boolean = { false }) {
        val address = canonicalMacAddress(macAddress)
        val request = synchronized(lock) {
            if (stopped) return
            val previous = pending
            if (previous != null) {
                val sameTarget = previous.address == address
                val joinsManual = !previous.fromSystemEvent && (fromSystemEvent || sameTarget)
                val joinsSystem = fromSystemEvent && sameTarget
                if (joinsManual || joinsSystem || (sameTarget && !previous.submitted)) {
                    // Android delivered another start ID even though both starts share the attempt.
                    previous.stopIfRefused = stopIfRefused
                    if (!fromSystemEvent) {
                        previous.fromSystemEvent = false
                        deferredSurfaceStop = null
                    }
                    return
                }
            }
            if (!fromSystemEvent) deferredSurfaceStop = null
            latestSelection = nextSelection.incrementAndGet()
            Selection(latestSelection, address, fromSystemEvent, stopIfRefused).also { pending = it }
        }
        scope.launch {
            val systemStart = synchronized(lock) {
                if (pending !== request) return@launch
                request.submitted = true
                request.fromSystemEvent
            }
            modular.requestServiceStart(address, systemStart) { allowed ->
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
    }

    private fun finishRefusedStart(request: Selection) {
        // The coordinator replies from its own scope. Android service lifecycle calls run on Main.
        scope.launch {
            synchronized(lock) {
                if (stopped || latestSelection != request.id || pending != null) return@synchronized
                deferredSurfaceStop?.let { close ->
                    deferredSurfaceStop = null
                    stopAfterSurfaceDisconnect(close.selection, close.sequence, close.stopService)
                }
                if (!stopped && sessionSelection == null && request.stopIfRefused()) stopped = true
            }
        }
    }

    /** Captures the service's ownership before a surface asks the coordinator to close its session. */
    fun modularSelectionForSurfaceDisconnect(): Long? = synchronized(lock) {
        sessionSelection.takeIf { !stopped && pending?.fromSystemEvent != false }
    }

    /** Accepts a delivered stop only while the same selection and coordinator close still own it. */
    fun stopAfterSurfaceDisconnect(
        expectedSelection: Long,
        closedSequence: Long,
        stopService: () -> Boolean,
    ): Boolean = synchronized(lock) {
        if (stopped || sessionSelection != expectedSelection) return false
        val state = modular.pilotState.value
        if (state.sequence != closedSequence || state.view.connection !is ModularPilotConnection.Closed) return false
        val request = pending
        if (request != null) {
            // A manual selection wins. A system start can still be refused by the coordinator.
            if (request.fromSystemEvent) {
                deferredSurfaceStop = SurfaceStop(expectedSelection, closedSequence, stopService)
            }
            return false
        }
        if (!stopService()) return false
        stopped = true
        // The coordinator already released this session.
        sessionSelection = null
        true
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
        var stopIfRefused: () -> Boolean,
    ) {
        var submitted = false
    }

    private class SurfaceStop(val selection: Long, val sequence: Long, val stopService: () -> Boolean)

    private companion object {
        val nextSelection = AtomicLong()
    }
}
