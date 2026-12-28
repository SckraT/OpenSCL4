package com.oppzippy.openscq30.features.soundcoredevice.service

import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import com.oppzippy.openscq30.features.modular.ModularPilotConnection
import com.oppzippy.openscq30.features.phonelink.canonicalMacAddress
import java.util.concurrent.atomic.AtomicLong
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/**
 * Chooses the backend of each connection selection and serializes the handover between the legacy path
 * and the modular session of the closed mode.
 *
 * A closed-mode selection first cancels the legacy connection and waits until its native attempt released
 * everything: a `Connecting` attempt has no manager yet, so `DeviceConnectionController.close()` alone
 * would let the old RFCOMM connect race the modular socket. A presence/SystemOpen request is handed to
 * the same handover through [LegacyConnectionGate] and [submitPresenceOpen]. Every request gets a
 * selection generation and a transition slot; disconnect, a stop or another selection bumps the
 * generation, so a pending presence or manual request is invalidated while the legacy connection is
 * still being released and can neither take ownership nor ask the coordinator to open. The shared
 * surfaces move to the modular presenter only after the legacy release finished.
 *
 * [disconnect] supersedes every pending selection and returns only after both backends released what
 * they held; `DeviceService` calls it for ACTION_DISCONNECT and [stop] on destroy.
 */
internal class DeviceServiceConnections(
    private val legacy: DeviceConnectionController,
    private val modular: AutoConnectCoordinator,
    private val isClosedMode: () -> Boolean,
    private val scope: CoroutineScope,
    private val onLegacySurfacesReleased: suspend () -> Unit = {},
    private val onLegacySurfacesAcquired: () -> Unit = {},
    private val onLegacyReleaseFailure: (Exception) -> Unit = {},
) {
    private val lock = Any()
    private val transitions = Mutex()

    /** Bumped by every selection, presence request, disconnect and stop; awaited work compares it. */
    private var selection = nextSelection.incrementAndGet()

    /** Set by [stop]: a destroyed service never starts another connection. */
    private var stopped = false

    /**
     * The device and origin of the request in [selection] while it is still pending.
     *
     * A presence event and the DeviceService start of the same device are one request: the later
     * trigger coalesces with the pending one. A manual selection of the pending device marks it as
     * manual: the autoconnect switch gates OS events only, so a manual request must still open when
     * autoconnect is off. Disconnect, stop and another device replace the pending request.
     */
    private var pendingMacAddress: String? = null
    private var pendingFromSystemEvent = false
    private var pendingManualRequested = false
    private var handoverInProgress = false

    /** True once this service selected the closed mode; the legacy surfaces and disconnect cleanup follow it. */
    @Volatile
    var modularUsed: Boolean = false
        private set

    /**
     * True while this service's connection is routed to the modular session: from the handover until a
     * switch back to legacy or a disconnect. This is the owner flag of the connected state, independent
     * of the closed-mode preference (which may change while the session stays active).
     */
    @Volatile
    var modularActive: Boolean = false
        private set

    /**
     * The saved target whose modular session this service currently owns, or null outside a closed-mode
     * connection. The address stays in the in-process service binding for selection and recovery only; it is
     * never part of the shared pilot state or of any log or screen text.
     */
    private val _modularTargetAddress = MutableStateFlow<String?>(null)
    val modularTargetAddress: StateFlow<String?> = _modularTargetAddress.asStateFlow()

    /** True while this service's modular session may still be open or opening. */
    private var modularSessionOpen = false

    fun select(macAddress: String, fromSystemEvent: Boolean = false) {
        val address = canonicalMacAddress(macAddress)
        val closed = isClosedMode()
        val request = synchronized(lock) {
            if (stopped) return
            if (closed && pendingMacAddress == address) {
                // The presence event and the DeviceService start of one device are one request.
                if (fromSystemEvent) {
                    pendingFromSystemEvent = true
                } else {
                    // A manual selection is not gated by the autoconnect switch and wins over a
                    // pending presence request for the same device.
                    pendingManualRequested = true
                }
                return
            }
            selection = nextSelection.incrementAndGet()
            handoverInProgress = true
            if (closed) {
                pendingMacAddress = address
                pendingFromSystemEvent = fromSystemEvent
                pendingManualRequested = !fromSystemEvent
            } else {
                pendingMacAddress = null
                pendingFromSystemEvent = false
                pendingManualRequested = false
            }
            selection
        }
        if (!closed) {
            if (!modularUsed) {
                // The default legacy path connects synchronously, exactly as before the closed mode.
                try {
                    onLegacySurfacesAcquired()
                    legacy.connect(macAddress)
                } finally {
                    finishPending(request)
                }
                return
            }
            scope.launch { switchToLegacy(macAddress, request) }
            return
        }
        modularUsed = true
        scope.launch { switchToModular(macAddress, request) }
    }

    /**
     * A presence/SystemOpen request for a saved device, handed over by [LegacyConnectionGate].
     *
     * It runs in the same selection generation and transition mutex as a manual selection, so a
     * disconnect, a stop or another selection while the legacy connection is released invalidates the
     * request before it can take ownership or ask the coordinator to open anything. Returns true when
     * this service took the request (a service that is stopping drops it as handled).
     */
    fun submitPresenceOpen(macAddress: String): Boolean {
        val address = canonicalMacAddress(macAddress)
        val request = synchronized(lock) {
            if (stopped) return true
            if (pendingMacAddress == address) {
                // The service start or an earlier presence of the same device is already pending: mark
                // that one request as system-originated instead of starting another one.
                pendingFromSystemEvent = true
                return true
            }
            selection = nextSelection.incrementAndGet()
            handoverInProgress = true
            pendingMacAddress = address
            pendingFromSystemEvent = true
            pendingManualRequested = false
            selection
        }
        modularUsed = true
        scope.launch { switchToModular(macAddress, request) }
        return true
    }

    /**
     * Ends this service's connection: cancels every pending selection and releases the legacy connection
     * and the modular session (subscription, command queue and socket).
     *
     * Returns after the release; calling it again is a no-op.
     */
    suspend fun disconnect() {
        synchronized(lock) {
            selection = nextSelection.incrementAndGet()
            handoverInProgress = false
            pendingMacAddress = null
            pendingFromSystemEvent = false
            pendingManualRequested = false
        }
        transitions.withLock { releaseAllLocked() }
    }

    /** Captures the service's ownership before a surface asks the coordinator to close its session. */
    fun modularSelectionForSurfaceDisconnect(): Long? = synchronized(lock) {
        selection.takeIf { !stopped && modularActive && !handoverInProgress }
    }

    /** Accepts a delivered stop only while the same selection and coordinator close still own it. */
    fun stopAfterSurfaceDisconnect(
        expectedSelection: Long,
        closedSequence: Long,
        stopService: () -> Boolean,
    ): Boolean = synchronized(lock) {
        if (stopped || !modularActive || selection != expectedSelection || handoverInProgress) return false
        val state = modular.pilotState.value
        if (state.sequence != closedSequence || state.view.connection !is ModularPilotConnection.Closed) return false
        if (!stopService()) return false
        stopped = true
        // The coordinator already released this session. Destruction must not send another disconnect.
        modularSessionOpen = false
        true
    }

    /** Ends the service's connections for good: like [disconnect], and later requests are dropped. */
    suspend fun stop() {
        synchronized(lock) {
            stopped = true
            selection = nextSelection.incrementAndGet()
            handoverInProgress = false
            pendingMacAddress = null
            pendingFromSystemEvent = false
            pendingManualRequested = false
        }
        transitions.withLock { releaseAllLocked() }
    }

    private suspend fun switchToModular(macAddress: String, request: Long) {
        transitions.withLock {
            try {
                if (!isCurrent(request)) return
                if (!releaseLegacySafely()) return
                if (!isCurrent(request)) return
                if (!isClosedMode()) return
                // Claim the origin and generation atomically before ownership or enqueue: a presence
                // request arriving from here on is a new request instead of changing this one.
                val fromSystemEvent = claimCurrentRequest(request) ?: return
                // A system-originated open must pass the coordinator's admission checks before the
                // shared surfaces and the ownership flag move to the modular presenter.
                if (!modular.canOpenSavedDevice(macAddress, fromSystemEvent)) return
                takeModularOwnership(macAddress)
                modular.requestSavedDeviceOpen(macAddress, fromSystemEvent = fromSystemEvent)
            } finally {
                finishPending(request)
            }
        }
    }

    private suspend fun switchToLegacy(macAddress: String, request: Long) {
        transitions.withLock {
            try {
                if (!isCurrent(request)) return
                // Do not start a legacy socket over a legacy connection that failed to release.
                if (!releaseLegacySafely()) return
                if (modularSessionOpen) {
                    modular.disconnectSession()
                    modularSessionOpen = false
                }
                modularActive = false
                _modularTargetAddress.value = null
                if (!isCurrent(request)) return
                onLegacySurfacesAcquired()
                legacy.connect(macAddress)
            } finally {
                finishPending(request)
            }
        }
    }

    private suspend fun releaseAllLocked() {
        releaseLegacySafely()
        if (modularSessionOpen) {
            modular.disconnectSession()
            modularSessionOpen = false
        }
        modularActive = false
        _modularTargetAddress.value = null
    }

    /**
     * Releases the legacy connection and reports a failure instead of throwing it away. Returns false
     * when the release failed: the modular session must not open over a legacy connection that may
     * still hold its socket.
     */
    private suspend fun releaseLegacySafely(): Boolean = try {
        legacy.release()
        true
    } catch (cancellation: CancellationException) {
        throw cancellation
    } catch (failure: Exception) {
        onLegacyReleaseFailure(failure)
        false
    }

    /**
     * Runs after the legacy release finished: only now do the shared surfaces move to the modular
     * presenter, and the modular session becomes the owner of the connection.
     */
    private suspend fun takeModularOwnership(macAddress: String) {
        onLegacySurfacesReleased()
        modularSessionOpen = true
        modularActive = true
        _modularTargetAddress.value = macAddress
    }

    private fun isCurrent(request: Long): Boolean = synchronized(lock) { selection == request }

    /**
     * Atomically claims [request]: returns its sealed origin (a manual request is never gated by the
     * autoconnect switch, a pure system request is) and closes the pending window, or null when the
     * request was superseded.
     */
    private fun claimCurrentRequest(request: Long): Boolean? = synchronized(lock) {
        if (selection != request) return null
        val fromSystemEvent = pendingFromSystemEvent && !pendingManualRequested
        pendingMacAddress = null
        pendingFromSystemEvent = false
        pendingManualRequested = false
        fromSystemEvent
    }

    private fun finishPending(request: Long) {
        synchronized(lock) {
            if (selection == request) {
                handoverInProgress = false
                pendingMacAddress = null
                pendingFromSystemEvent = false
                pendingManualRequested = false
            }
        }
    }

    private companion object {
        val nextSelection = AtomicLong()
    }
}

/**
 * Whether the service reports a connected device for the shared `DeviceService.isConnected`.
 *
 * The backend that owns the connection decides: while the modular session owns it the closed-mode
 * preference is irrelevant, so switching the preference off during an active session still follows
 * Reconnecting/Failed of that session; a stale legacy flag cannot win while modular owns the link.
 */
internal fun connectionConnected(
    modularOwnsConnection: Boolean,
    modularReady: Boolean,
    legacyConnected: Boolean,
    phoneLinkBlocked: Boolean = false,
): Boolean = !phoneLinkBlocked && if (modularOwnsConnection) modularReady else legacyConnected
