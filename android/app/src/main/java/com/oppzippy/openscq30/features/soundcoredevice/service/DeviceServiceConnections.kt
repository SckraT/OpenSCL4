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
    private var selection = nextSelection.incrementAndGet()
    private var stopped = false
    private var pending: Selection? = null
    private var sessionRequested = false

    /** In-process attribution only. The address never appears in surfaces or logs. */
    private val _modularTargetAddress = MutableStateFlow<String?>(null)
    val modularTargetAddress: StateFlow<String?> = _modularTargetAddress.asStateFlow()

    fun select(macAddress: String, fromSystemEvent: Boolean = false) {
        val address = canonicalMacAddress(macAddress)
        val request = synchronized(lock) {
            if (stopped) return
            val previous = pending
            if (fromSystemEvent && previous?.fromSystemEvent == false) return
            if (previous?.address == address) {
                if (fromSystemEvent || !previous.fromSystemEvent) return
                // A manual selection wins over an OS event for the same target.
                if (!previous.submitted) {
                    previous.fromSystemEvent = false
                    return
                }
            }
            selection = nextSelection.incrementAndGet()
            Selection(address, fromSystemEvent).also { pending = it }
        }
        scope.launch {
            val systemStart = synchronized(lock) {
                if (pending !== request) return@launch
                request.submitted = true
                request.fromSystemEvent
            }
            modular.requestServiceStart(address, systemStart) { allowed ->
                synchronized(lock) {
                    if (pending !== request) return@synchronized false
                    pending = null
                    if (!allowed) return@synchronized false
                    sessionRequested = true
                    _modularTargetAddress.value = address
                    true
                }
            }
        }
    }

    /** Captures the service's ownership before a surface asks the coordinator to close its session. */
    fun modularSelectionForSurfaceDisconnect(): Long? = synchronized(lock) {
        selection.takeIf { !stopped && sessionRequested && pending == null }
    }

    /** Accepts a delivered stop only while the same selection and coordinator close still own it. */
    fun stopAfterSurfaceDisconnect(
        expectedSelection: Long,
        closedSequence: Long,
        stopService: () -> Boolean,
    ): Boolean = synchronized(lock) {
        if (stopped || !sessionRequested || selection != expectedSelection || pending != null) return false
        val state = modular.pilotState.value
        if (state.sequence != closedSequence || state.view.connection !is ModularPilotConnection.Closed) return false
        if (!stopService()) return false
        stopped = true
        // The coordinator already released this session.
        sessionRequested = false
        true
    }

    /** Drops pending starts and returns after the coordinator releases this service's session. */
    suspend fun stop() {
        synchronized(lock) {
            stopped = true
            pending = null
        }
        closing.withLock {
            if (sessionRequested) {
                modular.disconnectSession()
                sessionRequested = false
            }
            _modularTargetAddress.value = null
        }
    }

    private class Selection(val address: String, var fromSystemEvent: Boolean) {
        var submitted = false
    }

    private companion object {
        val nextSelection = AtomicLong()
    }
}
