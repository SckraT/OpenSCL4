package com.oppzippy.openscq30.features.modular

import com.oppzippy.openscq30.lib.bindings.ModularRejection
import com.oppzippy.openscq30.lib.bindings.ModularServiceException
import com.oppzippy.openscq30.lib.wrapper.Value
import com.oppzippy.openscq30.ui.PendingSettingWrite
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withTimeoutOrNull

/** The result of one action submitted from the standard device screen. */
data class ModularSettingWriteFeedback(
    val settingId: String,
    val outcome: ModularPilotWriteOutcome? = null,
    val failure: ModularPilotOperationError? = null,
)

/**
 * The write path of the standard device screen, bound to the snapshot and session the user saw.
 *
 * A write is sent through the service's typed `writeSetting` with the displayed session token and revision.
 * The requested value is kept only as a pending marker until the session returns its typed result; the
 * confirmed snapshot remains the one published by the shared flow. A newer selection or session clears both
 * the pending marker and the feedback, and a result that returns after that reset is dropped, so a stale
 * answer of the previous device never appears on the new card.
 */
internal class ModularSettingsWriter(
    private val scope: CoroutineScope,
    private val sessionState: StateFlow<ModularPilotState>,
    private val writeSetting: suspend (
        settingId: String,
        value: Value,
        snapshotRevision: Long,
        sessionToken: ModularSessionToken,
    ) -> ModularPilotWriteOutcome,
    private val setLiveEqualizerOnDevice: suspend (
        value: Value,
        snapshotRevision: Long,
        sessionToken: ModularSessionToken,
    ) -> ModularPilotLiveEqualizerOutcome = { _, _, _ -> ModularPilotLiveEqualizerOutcome.Queued },
    private val isPhoneLinkBlocked: () -> Boolean = { false },
) {
    private val _pendingWrites = MutableStateFlow<Map<String, PendingSettingWrite>>(emptyMap())
    val pendingWrites: StateFlow<Map<String, PendingSettingWrite>> = _pendingWrites.asStateFlow()

    private val _feedback = MutableStateFlow<ModularSettingWriteFeedback?>(null)
    val feedback: StateFlow<ModularSettingWriteFeedback?> = _feedback.asStateFlow()

    private val lock = Any()

    /**
     * Serializes the published writes in submission order: a live value submitted before a catalog write
     * can never land after it, and the catalog write waits for the live publication it follows.
     */
    private val operations = Mutex()
    private var epoch = 0L
    private var nextBatchId = 0L
    private var batchActive = false
    private var seenSession = false
    private var lastToken: ModularSessionToken? = null
    private var lastTargetKey = 0L
    private var lastAwaitingAudioProfile = false
    private var lastReady = false

    init {
        scope.launch {
            sessionState.collect { state ->
                synchronized(lock) {
                    val ready = state.view.connection is ModularPilotConnection.Ready
                    val leftReady = lastReady && !ready
                    val audioPause = leftReady && state.awaitingAudioProfile
                    if (!seenSession || state.sessionToken != lastToken || audioTargetChanged(state) ||
                        (leftReady && !audioPause)
                    ) {
                        seenSession = true
                        lastToken = state.sessionToken
                        resetLocked()
                    } else if (audioPause && _feedback.value?.outcome?.let(::successSnapshot) != null) {
                        // Keep the in-flight write's epoch so its typed interruption can still be published.
                        _feedback.value = null
                    }
                    lastTargetKey = state.targetKey
                    lastAwaitingAudioProfile = state.awaitingAudioProfile
                    lastReady = ready
                }
            }
        }
    }

    /**
     * Clears the pending marker and result of the previous target.
     *
     * Called when a selection starts, before the coordinator publishes the new target's message. A result
     * that returns afterwards belongs to the previous epoch and is ignored.
     */
    fun resetForNewSelection() {
        synchronized(lock) { resetLocked() }
    }

    /**
     * Applies [values] in the order the existing screen sent them, each bound to the displayed revision.
     *
     * Most editors send one value. The positioned mode scale sends its mode and strength together; the next
     * setting of such a batch is bound to the fresh confirmed revision rather than the already consumed one.
     * The batch keeps its pending markers and rejects another submission until the whole batch has finished,
     * so the screen cannot re-enable the controls while waiting for the fresh revision between two steps.
     */
    fun submitSettingWrites(displayed: ModularPilotState, values: List<Pair<String, Value>>) {
        if (values.isEmpty() || isControlBlocked()) return
        val startEpoch = synchronized(lock) {
            if (batchActive) return
            batchActive = true
            epoch
        }
        scope.launch {
            val batchId = synchronized(lock) {
                if (epoch != startEpoch) return@launch
                nextBatchId += 1
                _pendingWrites.update { pending ->
                    pending + values.associate { (settingId, value) ->
                        settingId to PendingSettingWrite(value, nextBatchId)
                    }
                }
                nextBatchId
            }
            try {
                operations.withLock { writeValues(displayed, values, startEpoch) }
            } finally {
                if (!isStale(startEpoch)) {
                    _pendingWrites.update { pending ->
                        pending.filterValues { it.batchId != batchId }
                    }
                }
                synchronized(lock) {
                    if (epoch == startEpoch) batchActive = false
                }
            }
        }
    }

    /**
     * Applies one remembered-source action through the same pending/feedback path as a setting write.
     *
     * The action is bound to the displayed session token and revision and submits the opaque source token, never
     * an index. The confirmed source list changes only through the next session revision; the typed result is
     * feedback, not an optimistic list mutation. Another setting batch or peer action waits until this one ends.
     */
    fun submitPeerAction(
        displayed: ModularPilotState,
        peerId: Long,
        action: ModularPilotPeerAction,
        writePeer: suspend (
            peerId: Long,
            action: ModularPilotPeerAction,
            snapshotRevision: Long,
            sessionToken: ModularSessionToken,
        ) -> ModularPilotWriteOutcome,
    ) {
        if (isControlBlocked() || displayed.view.peerReadRequiresReconnect) return
        val startEpoch = synchronized(lock) {
            if (batchActive) return
            batchActive = true
            epoch
        }
        scope.launch {
            val batchId = synchronized(lock) {
                if (epoch != startEpoch) return@launch
                nextBatchId += 1
                _pendingWrites.update { pending ->
                    pending + (PEER_SETTING_ID to PendingSettingWrite(Value.BoolValue(true), nextBatchId))
                }
                nextBatchId
            }
            try {
                if (isStale(startEpoch) || isControlBlocked()) return@launch
                refusalReason(displayed.view.connection, displayed.sessionToken)?.let { reason ->
                    publishFeedback(
                        startEpoch,
                        ModularSettingWriteFeedback(
                            PEER_SETTING_ID,
                            outcome = ModularPilotWriteOutcome.Rejected(reason),
                        ),
                    )
                    return@launch
                }
                val token = displayed.sessionToken ?: return@launch
                publishFeedback(startEpoch, null)
                val outcome = try {
                    writePeer(peerId, action, displayed.view.revision, token)
                } catch (_: ModularSessionReplacedException) {
                    ModularPilotWriteOutcome.Rejected(ModularPilotRejection.STALE_SESSION)
                } catch (_: ModularSessionNotOpenException) {
                    ModularPilotWriteOutcome.Rejected(ModularPilotRejection.CLOSED)
                } catch (failure: ModularServiceException) {
                    if (!isStale(startEpoch)) {
                        _feedback.value = ModularSettingWriteFeedback(
                            settingId = PEER_SETTING_ID,
                            failure = failure.toPilotOperationError(),
                        )
                    }
                    return@launch
                } catch (failure: CancellationException) {
                    throw failure
                } catch (_: Throwable) {
                    if (!isStale(startEpoch)) {
                        _feedback.value = ModularSettingWriteFeedback(
                            settingId = PEER_SETTING_ID,
                            failure = ModularPilotOperationError.RUNTIME_UNAVAILABLE,
                        )
                    }
                    return@launch
                }
                publishFeedback(
                    startEpoch,
                    ModularSettingWriteFeedback(
                        settingId = PEER_SETTING_ID,
                        outcome = guardOutcome(outcome),
                    ),
                )
            } finally {
                if (!isStale(startEpoch)) {
                    _pendingWrites.update { pending ->
                        pending.filterValues { it.batchId != batchId }
                    }
                }
                synchronized(lock) {
                    if (epoch == startEpoch) batchActive = false
                }
            }
        }
    }

    /**
     * Refreshes the remembered-source list of the displayed snapshot.
     *
     * The refresh is bound to the displayed session token and revision and serialized with the
     * other writes. A refresh is read-only, so no pending marker is shown; its typed outcome is
     * reported through the same feedback as a setting write so a refusal or failed read is visible
     * instead of being swallowed. A stale revision or replaced session is a harmless race and is
     * left to the next confirmed snapshot.
     */
    fun submitPeerRefresh(
        displayed: ModularPilotState,
        refreshPeers: suspend (snapshotRevision: Long, sessionToken: ModularSessionToken) -> ModularPilotWriteOutcome,
    ) {
        if (displayed.view.peerReadRequiresReconnect) return
        val startEpoch = synchronized(lock) { epoch }
        scope.launch {
            val token = displayed.sessionToken ?: return@launch
            val outcome = try {
                operations.withLock {
                    if (isStale(startEpoch) || isControlBlocked()) return@launch
                    refreshPeers(displayed.view.revision, token)
                }
            } catch (_: ModularSessionReplacedException) {
                ModularPilotWriteOutcome.Rejected(ModularPilotRejection.STALE_SESSION)
            } catch (_: ModularSessionNotOpenException) {
                ModularPilotWriteOutcome.Rejected(ModularPilotRejection.CLOSED)
            } catch (failure: ModularServiceException) {
                if (!isStale(startEpoch) && !isControlBlocked()) {
                    _feedback.value = ModularSettingWriteFeedback(
                        settingId = PEER_SETTING_ID,
                        failure = failure.toPilotOperationError(),
                    )
                }
                return@launch
            } catch (failure: CancellationException) {
                throw failure
            } catch (_: Throwable) {
                if (!isStale(startEpoch) && !isControlBlocked()) {
                    _feedback.value = ModularSettingWriteFeedback(
                        settingId = PEER_SETTING_ID,
                        failure = ModularPilotOperationError.RUNTIME_UNAVAILABLE,
                    )
                }
                return@launch
            }
            if (isStale(startEpoch) || isControlBlocked()) return@launch
            when (outcome) {
                is ModularPilotWriteOutcome.Failed,
                ModularPilotWriteOutcome.UnsupportedOutcome,
                -> _feedback.value = ModularSettingWriteFeedback(
                    settingId = PEER_SETTING_ID,
                    outcome = outcome,
                )

                is ModularPilotWriteOutcome.Rejected -> {
                    if (outcome.reason != ModularPilotRejection.STALE_REVISION &&
                        outcome.reason != ModularPilotRejection.STALE_SESSION
                    ) {
                        _feedback.value = ModularSettingWriteFeedback(
                            settingId = PEER_SETTING_ID,
                            outcome = outcome,
                        )
                    }
                }

                else -> Unit
            }
        }
    }

    /**
     * Re-reads the remembered-source list for the automatic loop of the Sources screen.
     *
     * Unlike [submitPeerRefresh] this read does not publish command feedback. If reconnecting is
     * needed to read the list again, the session view reports that independently of this command. It
     * never waits behind this writer's own operations: a setting batch, a source action or another
     * refresh leaves the session alone for this tick. The service and the session still serialize
     * every command, so a read that expires in the session queue is an unsuccessful read. The
     * returned flag tells the loop whether it may keep polling: an unsuccessful read stops it until
     * the user asks for a refresh, so a device that cannot answer does not occupy the session on
     * every interval.
     */
    suspend fun refreshPeersForLoop(
        displayed: ModularPilotState,
        refreshPeers: suspend (snapshotRevision: Long, sessionToken: ModularSessionToken) -> ModularPilotWriteOutcome,
    ): Boolean {
        if (displayed.view.peerReadRequiresReconnect) return false
        val startEpoch = synchronized(lock) { epoch }
        val token = displayed.sessionToken ?: return true
        if (synchronized(lock) { batchActive } || _pendingWrites.value.isNotEmpty()) return true
        if (refusalReason(displayed.view.connection, token) != null) return true
        if (!operations.tryLock()) return true
        try {
            if (isStale(startEpoch)) return true
            if (isControlBlocked()) return false
            val outcome = try {
                refreshPeers(displayed.view.revision, token)
            } catch (_: ModularSessionReplacedException) {
                ModularPilotWriteOutcome.Rejected(ModularPilotRejection.STALE_SESSION)
            } catch (_: ModularSessionNotOpenException) {
                ModularPilotWriteOutcome.Rejected(ModularPilotRejection.CLOSED)
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (_: Throwable) {
                return false
            }
            if (isStale(startEpoch)) return true
            return when (outcome) {
                is ModularPilotWriteOutcome.Applied,
                is ModularPilotWriteOutcome.AlreadyInState,
                is ModularPilotWriteOutcome.Accepted,
                -> true

                is ModularPilotWriteOutcome.Rejected ->
                    outcome.reason == ModularPilotRejection.STALE_REVISION ||
                        outcome.reason == ModularPilotRejection.STALE_SESSION

                else -> false
            }
        } finally {
            operations.unlock()
        }
    }

    private suspend fun writeValues(
        displayed: ModularPilotState,
        values: List<Pair<String, Value>>,
        startEpoch: Long,
    ) {
        var current = displayed
        for ((index, pair) in values.withIndex()) {
            if (isStale(startEpoch) || isControlBlocked()) return
            val (settingId, value) = pair
            refusalReason(current.view.connection, current.sessionToken)?.let { reason ->
                publishFeedback(
                    startEpoch,
                    ModularSettingWriteFeedback(
                        settingId,
                        outcome = ModularPilotWriteOutcome.Rejected(reason),
                    ),
                )
                return
            }
            val token = current.sessionToken ?: return
            publishFeedback(startEpoch, null)
            val outcome = try {
                writeSetting(settingId, value, current.view.revision, token)
            } catch (_: ModularSessionReplacedException) {
                ModularPilotWriteOutcome.Rejected(ModularPilotRejection.STALE_SESSION)
            } catch (_: ModularSessionNotOpenException) {
                ModularPilotWriteOutcome.Rejected(ModularPilotRejection.CLOSED)
            } catch (failure: ModularServiceException) {
                if (!isStale(startEpoch)) {
                    _feedback.value = ModularSettingWriteFeedback(
                        settingId = settingId,
                        failure = failure.toPilotOperationError(),
                    )
                }
                return
            } catch (failure: CancellationException) {
                throw failure
            } catch (_: Throwable) {
                if (!isStale(startEpoch)) {
                    _feedback.value = ModularSettingWriteFeedback(
                        settingId = settingId,
                        failure = ModularPilotOperationError.RUNTIME_UNAVAILABLE,
                    )
                }
                return
            }
            if (isStale(startEpoch)) return
            val guarded = guardOutcome(outcome)
            publishFeedback(startEpoch, ModularSettingWriteFeedback(settingId = settingId, outcome = guarded))
            if (guarded !== outcome) return
            if (index == values.lastIndex) return

            val expected = successSnapshot(outcome) ?: return
            val fresh = awaitFreshState(token, expected) ?: return
            if (isStale(startEpoch)) return
            current = fresh
        }
    }

    /**
     * Publishes one live equalizer curve for the snapshot the bands were displayed from.
     *
     * The session's own live-equalizer channel coalesces rapid positions and orders them against accepted
     * commands, so no timer lives here. A queued value is not a confirmation and never changes the
     * confirmed snapshot: the confirmed curve arrives with a later session revision. A typed refusal is
     * shown through the same feedback as a catalog write; a result of a replaced session is dropped.
     */
    fun setLiveEqualizer(displayed: ModularPilotState, values: List<Short>) {
        if (values.isEmpty() || isControlBlocked()) return
        val token = displayed.sessionToken ?: return
        val snapshotRevision = displayed.view.revision
        val startEpoch = synchronized(lock) {
            if (batchActive) return
            epoch
        }
        scope.launch {
            val outcome = try {
                operations.withLock {
                    if (isStale(startEpoch) || isControlBlocked() || synchronized(lock) { batchActive }) {
                        return@withLock null
                    }
                    setLiveEqualizerOnDevice(Value.I16VecValue(values), snapshotRevision, token)
                }
            } catch (_: ModularSessionReplacedException) {
                ModularPilotLiveEqualizerOutcome.Rejected(ModularPilotRejection.STALE_SESSION)
            } catch (_: ModularSessionNotOpenException) {
                ModularPilotLiveEqualizerOutcome.Rejected(ModularPilotRejection.CLOSED)
            } catch (failure: ModularServiceException) {
                if (!isStale(startEpoch) && !isControlBlocked()) {
                    _feedback.value = ModularSettingWriteFeedback(
                        settingId = VOLUME_ADJUSTMENTS,
                        failure = failure.toPilotOperationError(),
                    )
                }
                return@launch
            } catch (failure: CancellationException) {
                throw failure
            } catch (_: Throwable) {
                if (!isStale(startEpoch) && !isControlBlocked()) {
                    _feedback.value = ModularSettingWriteFeedback(
                        settingId = VOLUME_ADJUSTMENTS,
                        failure = ModularPilotOperationError.RUNTIME_UNAVAILABLE,
                    )
                }
                return@launch
            }
            if (outcome == null) return@launch
            if (isStale(startEpoch)) return@launch
            if (isControlBlocked()) return@launch
            if (outcome is ModularPilotLiveEqualizerOutcome.Rejected) {
                _feedback.value = ModularSettingWriteFeedback(
                    settingId = VOLUME_ADJUSTMENTS,
                    outcome = ModularPilotWriteOutcome.Rejected(outcome.reason),
                )
            }
        }
    }

    private fun publishFeedback(startEpoch: Long, feedback: ModularSettingWriteFeedback?) {
        synchronized(lock) {
            val current = sessionState.value
            if (epoch == startEpoch && current.sessionToken == lastToken && !audioTargetChanged(current)) {
                _feedback.value = feedback
            }
        }
    }

    // A re-entered screen can republish the same live target with a new key. Only an audio pause
    // retains an interrupted action's feedback beyond Ready, and that feedback belongs to the paused target.
    private fun audioTargetChanged(state: ModularPilotState): Boolean =
        (lastAwaitingAudioProfile || state.awaitingAudioProfile) && state.targetKey != lastTargetKey

    private fun isControlBlocked(): Boolean = sessionState.value.awaitingAudioProfile || isPhoneLinkBlocked()

    /**
     * A write that completed across the phone's Bluetooth link loss may have
     * reached a still-open RFCOMM socket, but its result cannot be presented as
     * applied while Android no longer reports the phone link to the device.
     */
    private fun guardOutcome(outcome: ModularPilotWriteOutcome): ModularPilotWriteOutcome =
        outcome.unconfirmedOnPhoneLinkBlock(isControlBlocked())

    private suspend fun awaitFreshState(
        token: ModularSessionToken,
        expected: ModularPilotSnapshot,
    ): ModularPilotState? {
        fun matches(state: ModularPilotState): Boolean {
            if (state.sessionToken != token) return false
            val snapshot = (state.view.connection as? ModularPilotConnection.Ready)?.snapshot ?: return false
            // Command outcome snapshots carry confirmed setting values; the remembered-source list belongs to
            // the session view of a revision. Compare the state fields here so a batch on a model with sources
            // still waits for the fresh revision instead of timing out on the projection-only peer field.
            return snapshot.copy(peers = null) == expected.copy(peers = null)
        }

        return withTimeoutOrNull(FRESH_STATE_TIMEOUT_MILLIS) {
            sessionState.first { state ->
                state.awaitingAudioProfile || state.sessionToken != token || matches(state)
            }.takeIf(::matches)
        }
    }

    private fun refusalReason(
        connection: ModularPilotConnection,
        token: ModularSessionToken?,
    ): ModularPilotRejection? = when {
        connection is ModularPilotConnection.Ready && token != null -> null
        connection is ModularPilotConnection.ReadOnly -> ModularPilotRejection.READ_ONLY
        connection is ModularPilotConnection.Closed -> ModularPilotRejection.CLOSED
        else -> ModularPilotRejection.NOT_READY
    }

    private fun successSnapshot(outcome: ModularPilotWriteOutcome): ModularPilotSnapshot? = when (outcome) {
        is ModularPilotWriteOutcome.Applied -> outcome.snapshot
        is ModularPilotWriteOutcome.AlreadyInState -> outcome.snapshot
        is ModularPilotWriteOutcome.Accepted -> outcome.snapshot
        else -> null
    }

    private fun isStale(startEpoch: Long): Boolean = synchronized(lock) { epoch != startEpoch }

    private fun resetLocked() {
        epoch += 1
        batchActive = false
        _pendingWrites.value = emptyMap()
        _feedback.value = null
    }

    private companion object {
        const val FRESH_STATE_TIMEOUT_MILLIS = 5_000L
        const val VOLUME_ADJUSTMENTS = "volumeAdjustments"
        const val PEER_SETTING_ID = "dualConnectionsDevices"
    }
}
