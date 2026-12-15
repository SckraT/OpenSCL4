package com.oppzippy.openscq30.features.soundcoredevice.service

import com.oppzippy.openscq30.lib.bindings.SessionFailureReason
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

/** Owns the native connection for the service, independently of any bound screen. */
internal class DeviceConnectionController(
    private val scope: CoroutineScope,
    private val connectDevice: suspend (String) -> DeviceConnectionManager,
    private val onConnectionFailure: (Exception) -> Unit,
) : AutoCloseable {
    val connectionStatusFlow = MutableStateFlow<ConnectionStatus>(ConnectionStatus.AwaitingConnection)
    private var connectionJob: Job? = null
    private var sessionStatusJob: Job? = null
    private val releaseMutex = Mutex()

    fun connect(macAddress: String) = connect(macAddress, replaceLost = false)

    /**
     * A manual retry only applies after [ConnectionStatus.Lost]. During [ConnectionStatus.Recovering] the
     * native session is already retrying and a second session must not be opened.
     */
    fun retry() {
        val current = connectionStatusFlow.value
        if (current is ConnectionStatus.Lost) connect(current.macAddress, replaceLost = true)
    }

    /** Starts a new recovery budget when the lost device becomes reachable again. */
    fun retryIfLostFor(macAddress: String) {
        val current = connectionStatusFlow.value
        if (current is ConnectionStatus.Lost && current.macAddress.equals(macAddress, ignoreCase = true)) {
            connect(current.macAddress, replaceLost = true)
        }
    }

    private fun connect(macAddress: String, replaceLost: Boolean) {
        val current = connectionStatusFlow.value
        if (!replaceLost && current.isSameSession(macAddress)) return

        val previousJob = connectionJob
        previousJob?.cancel()
        sessionStatusJob?.cancel()
        connectionStatusFlow.value = ConnectionStatus.Connecting(macAddress)
        current.deviceManager?.close()

        val job = scope.launch(start = CoroutineStart.LAZY) {
            var manager: DeviceConnectionManager? = null
            try {
                // A superseded native connection must finish its cancellation before opening another one.
                withContext(NonCancellable) { previousJob?.join() }
                currentCoroutineContext().ensureActive()
                manager = connectDevice(macAddress)
                currentCoroutineContext().ensureActive()
                val connectedManager = checkNotNull(manager)
                connectionStatusFlow.value = ConnectionStatus.Connected(connectedManager, macAddress)
                monitorSession(connectedManager, macAddress)
                manager = null // Ownership has moved to connectionStatusFlow.
            } catch (ex: CancellationException) {
                throw ex
            } catch (ex: Exception) {
                currentCoroutineContext().ensureActive()
                // The initial connect shares the recovery budget, so its failure is lost, not an explicit close.
                connectionStatusFlow.value = ConnectionStatus.Lost(
                    deviceManager = null,
                    macAddress = macAddress,
                    reason = SessionFailureReason.CONNECTION_FAILED,
                )
                onConnectionFailure(ex)
            } finally {
                // A native backend may finish after cancellation; never leak its returned handle.
                manager?.close()
            }
        }
        connectionJob = job
        job.start()
    }

    private fun monitorSession(manager: DeviceConnectionManager, macAddress: String) {
        sessionStatusJob = scope.launch {
            manager.sessionStatusFlow.collect { state ->
                // A monitor for a superseded manager must not overwrite the current connection.
                if (connectionStatusFlow.value.deviceManager !== manager) return@collect
                connectionStatusFlow.value = when (state) {
                    SessionConnectionState.Connected -> ConnectionStatus.Connected(manager, macAddress)

                    is SessionConnectionState.Recovering -> ConnectionStatus.Recovering(
                        manager,
                        macAddress,
                        state.attempt,
                        state.reason,
                    )

                    is SessionConnectionState.Lost -> ConnectionStatus.Lost(manager, macAddress, state.reason)

                    SessionConnectionState.Connecting, SessionConnectionState.Closed -> connectionStatusFlow.value
                }
            }
        }
    }

    override fun close() {
        connectionJob?.cancel()
        sessionStatusJob?.cancel()
        // Keep the cancelled job so a retry on a still-bound service waits for native cleanup.
        val current = connectionStatusFlow.value
        connectionStatusFlow.value = ConnectionStatus.Disconnected
        current.deviceManager?.close()
    }

    /**
     * Cancels the legacy connection and waits until its native attempt released everything.
     *
     * A connect attempt can still be inside the blocking native call when it is cancelled. Joining its job
     * waits for the attempt's `finally` that closes the manager it may still produce, so another backend
     * opens its socket only after the legacy path released it. A controller without a legacy session
     * (the closed mode never used it) keeps its status.
     */
    suspend fun release() {
        // A second caller (for example a presence event while a manual selection already releases the
        // legacy connection) waits for the same release instead of returning while the native attempt
        // is still finishing.
        releaseMutex.withLock {
            withContext(NonCancellable) {
                val job = connectionJob
                val statusJob = sessionStatusJob
                connectionJob = null
                sessionStatusJob = null
                job?.cancel()
                statusJob?.cancel()
                val current = connectionStatusFlow.value
                if (current.holdsLegacySession()) {
                    connectionStatusFlow.value = ConnectionStatus.Disconnected
                }
                var closeFailure: Exception? = null
                try {
                    current.deviceManager?.close()
                } catch (failure: Exception) {
                    // Keep waiting for the native attempt before reporting: a caller must not open a
                    // modular socket over a legacy connection whose cleanup is still in flight.
                    closeFailure = failure
                }
                job?.join()
                statusJob?.join()
                closeFailure?.let { throw it }
            }
        }
    }
}
