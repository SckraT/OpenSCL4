package io.github.sckrat.openscl4.features.modular

import androidx.lifecycle.SavedStateHandle
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dagger.hilt.android.lifecycle.HiltViewModel
import io.github.sckrat.openscl4.features.autoconnect.AutoConnectCoordinator
import io.github.sckrat.openscl4.features.autoconnect.DisconnectOutcome
import io.github.sckrat.openscl4.features.phonelink.BluetoothAccess
import io.github.sckrat.openscl4.features.phonelink.PhoneLinkControlGate
import io.github.sckrat.openscl4.features.phonelink.PhoneLinkMonitor
import io.github.sckrat.openscl4.features.phonelink.PhoneLinkReopenRequest
import io.github.sckrat.openscl4.features.phonelink.onPhoneLinkReturn
import io.github.sckrat.openscl4.lib.bindings.ModularProfileStoreException
import io.github.sckrat.openscl4.lib.bindings.ModularServiceException
import io.github.sckrat.openscl4.lib.bindings.ModularSoundModeSetting
import javax.inject.Inject
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** State the modular demo screen renders. */
data class DemoSessionUiState(
    val view: SessionView = SessionView(
        revision = 0,
        generation = 0,
        connection = SessionConnection.Closed,
    ),
    val busy: Boolean = false,
    /** The phone's Bluetooth link to the controlled device is lost or not yet re-confirmed. */
    val phoneLinkBlocked: Boolean = false,
    /** The phone link returned and the session needs a fresh confirmed synchronization. */
    val phoneLinkSyncing: Boolean = false,
    val cycle: SessionCycle? = null,
    val operationError: SessionOperationError? = null,
    /** The result of the last single-field write: mode, LDAC or quick preset. */
    val lastWrite: SessionWriteOutcome? = null,
    /** The quick preset captured from the confirmed state, if the user captured one. */
    val quickPreset: SessionQuickPreset? = null,
    /** The session's typed result of applying [quickPreset]. */
    val quickPresetResult: SessionWriteOutcome? = null,
    /** Quick presets migrated from the 1.x profile store for the connected model. */
    val storedPresets: List<String> = emptyList(),
    /** The stored revision of each listed migrated preset. */
    val storedPresetRevisions: Map<String, Long> = emptyMap(),
    /** Why the migrated preset library cannot be read; null while it reads normally. */
    val storedPresetsFailure: StoredQuickPresetFailure? = null,
    /** The session's typed result of applying one migrated quick preset. */
    val storedPresetResult: SessionStoredPresetResult? = null,
    /** Both writes of the change-and-restore equalizer action. */
    val equalizerCycle: SessionCycle? = null,
    /**
     * The session that published [view].
     *
     * Every action is bound to this token, so a write decided from the displayed snapshot can never reach
     * the session that replaced it. A null token is a typed refusal, not a write to whatever is open now.
     */
    val sessionToken: ModularSessionToken? = null,
    /** The monotonic published revision this state came from. */
    val sequence: Long = 0L,
    val awaitingAudioProfile: Boolean = false,
) {
    val isClosed: Boolean
        get() = view.connection is SessionConnection.Closed

    /** The recovery window ended or a terminal cause arrived: the screen offers the existing Retry action. */
    val canRetry: Boolean
        get() = !awaitingAudioProfile && view.connection is SessionConnection.Failed

    /** The confirmed snapshot the screen displays, retained through link loss. */
    val snapshot: SessionSnapshot?
        get() = when (val connection = view.connection) {
            is SessionConnection.Ready -> connection.snapshot
            is SessionConnection.Reconnecting -> connection.lastConfirmed
            is SessionConnection.ReadOnly -> connection.lastConfirmed
            is SessionConnection.Failed -> connection.lastConfirmed
            else -> null
        }

    /** A write is admitted only on a fresh confirmed state of this connection and its phone link. */
    val isWritable: Boolean
        get() = !busy && !phoneLinkBlocked && view.connection is SessionConnection.Ready

    // The projection already folds capability and confirmed-state admission into availability; the screen
    // only renders that decision instead of re-deriving it.
    val canChangeMode: Boolean
        get() = isWritable &&
            snapshot?.modeAvailability is SessionAvailability.Available &&
            snapshot?.modeOptions?.isNotEmpty() == true

    val canChangeEqualizer: Boolean
        get() = isWritable && snapshot?.equalizer?.availability is SessionAvailability.Available

    val canToggleLdac: Boolean
        get() = isWritable && snapshot?.ldac?.availability is SessionAvailability.Available

    /** The session decides whether the captured fields can be applied; the screen only offers the action. */
    val canApplyQuickPreset: Boolean
        get() = isWritable && quickPreset != null

    /** A migrated preset can be applied while a fresh confirmed state of this session is shown. */
    val canApplyStoredPreset: Boolean
        get() = isWritable && storedPresets.isNotEmpty()

    /** The identity of each listed migrated preset: the exact record the card was built for. */
    val storedPresetTargets: List<StoredQuickPresetTarget>
        get() {
            val model = snapshot?.model ?: return emptyList()
            return storedPresets.mapNotNull { name ->
                storedPresetRevisions[name]?.let { presetRevision ->
                    StoredQuickPresetTarget(model, name, presetRevision, sessionToken, view.generation)
                }
            }
        }

    /** The preset card stays visible to report a store that cannot be read. */
    val showsStoredPresetCard: Boolean
        get() = storedPresets.isNotEmpty() || storedPresetsFailure != null

    val canCaptureQuickPreset: Boolean
        get() = !busy && !phoneLinkBlocked && view.connection is SessionConnection.Ready && snapshot != null
}

/**
 * Drives the existing modular demo screen.
 *
 * The session itself belongs to [ModularDeviceService]; opening and reopening it belong to
 * [AutoConnectCoordinator], so a manual open, an OS event and a typed session loss share one queue and the
 * screen only renders the existing connection states. The screen consumes the coordinator's single shared
 * [AutoConnectCoordinator.sessionState] flow: leaving the screen clears this view model while the service keeps
 * the session and its subscription alive.
 *
 * Every setting action hands the session's typed result back to the screen instead of assuming the
 * requested value was applied. The screen and the system surfaces order revisions by the coordinator's
 * monotonic surface sequence, so a replaced session that restarts its own generation from one is still
 * accepted, and a delayed revision or write result of the old session can never change the new one's state.
 */
@HiltViewModel
class DemoSessionViewModel @Inject constructor(
    private val service: ModularDeviceService,
    private val coordinator: AutoConnectCoordinator,
    private val storedPresets: StoredQuickPresetLibrary,
    private val phoneLinkMonitor: PhoneLinkMonitor,
    savedState: SavedStateHandle,
) : ViewModel() {
    private val _uiState = MutableStateFlow(DemoSessionUiState())
    val uiState: StateFlow<DemoSessionUiState> = _uiState.asStateFlow()

    private var lastSequence = -1L
    private val phoneLinkGate = PhoneLinkControlGate()
    private var phoneLinkReopen: PhoneLinkReopenRequest? = null

    /** The model whose migrated presets are loaded, so revisions do not reread the store. */
    private var storedPresetsModel: String? = null

    /** The newest read of the migrated identities; only it may publish its list. */
    private var storedPresetsLoadGeneration = 0L

    init {
        phoneLinkMonitor.start()
        viewModelScope.launch {
            combine(coordinator.sessionState, phoneLinkMonitor.snapshot) { state, signals -> state to signals }
                .collect { (state, signals) ->
                    if (state.savedTarget != null) {
                        // An OS event can take over the shared session. Never display or control that
                        // saved device from the demo, including during discovery or after a failure.
                        _uiState.value = DemoSessionUiState(sequence = state.sequence)
                        return@collect
                    }
                    val ready = state.view.connection is SessionConnection.Ready
                    val freshness = phoneLinkGate.update(
                        signals = signals,
                        address = coordinator.activeTargetAddress(),
                        liveSession = ready,
                        sessionToken = state.sessionToken,
                        ready = ready,
                    )
                    val physicallyBlocked = freshness.blocked && !freshness.needsFreshSync &&
                        signals.access != BluetoothAccess.Unknown
                    if (!freshness.blocked || physicallyBlocked) {
                        phoneLinkReopen = null
                    }
                    if (!state.awaitingAudioProfile && freshness.needsFreshSync) {
                        phoneLinkReopen = phoneLinkReopen.onPhoneLinkReturn(
                            state.view.connection,
                            state.sequence,
                        ) {
                            coordinator.requestSessionReopen(
                                expectedRevision = state.sequence,
                                fromPhoneLinkReturn = true,
                            )
                        }
                    }
                    if (state.sequence > lastSequence) {
                        lastSequence = state.sequence
                        var replaced = false
                        _uiState.update { current ->
                            val updated = current.copy(
                                view = state.view,
                                sessionToken = state.sessionToken,
                                sequence = state.sequence,
                                phoneLinkBlocked = freshness.blocked,
                                phoneLinkSyncing = freshness.needsFreshSync,
                                awaitingAudioProfile = state.awaitingAudioProfile,
                            )
                            replaced = !updated.sameConnectionAs(current)
                            if (replaced) {
                                // Another model, device or connection is another library: a card of the
                                // previous session must not act on the new one, so the list is cleared until
                                // the read of the new session publishes. The identity and the cleared list are
                                // published in one update, so no observer sees the new session with the list
                                // of the previous one.
                                updated.copy(
                                    operationError = null,
                                    cycle = null,
                                    lastWrite = null,
                                    equalizerCycle = null,
                                    quickPresetResult = null,
                                    storedPresets = emptyList(),
                                    storedPresetRevisions = emptyMap(),
                                    storedPresetsFailure = null,
                                    storedPresetResult = null,
                                )
                            } else {
                                updated
                            }
                        }
                        if (replaced) {
                            storedPresetsModel = null
                        }
                        (state.view.connection as? SessionConnection.Ready)?.snapshot?.let { snapshot ->
                            loadStoredPresets(snapshot.model)
                        }
                    } else {
                        _uiState.update {
                            it.copy(
                                phoneLinkBlocked = freshness.blocked,
                                phoneLinkSyncing = freshness.needsFreshSync,
                            )
                        }
                    }
                }
        }
        // The store is published at application start and again by the explicit
        // Retry; a screen opened before either finishes reloads its list instead
        // of keeping the empty result of its first read.
        viewModelScope.launch {
            storedPresets.storeUpdates.collect {
                storedPresetsModel = null
                _uiState.value.snapshot?.model?.let { model -> loadStoredPresets(model) }
            }
        }
        // A screen that shows a closed session asks for one on first entry; after an explicit Disconnect it
        // keeps the closed session and offers Connect, and a session that ended with a typed cause keeps its
        // cause and the Retry action. Reopening the screen never bypasses either decision.
        val displayed = coordinator.sessionState.value
        val firstEntry = !savedState.contains("demoEntered")
        savedState["demoEntered"] = true
        val initialDemo = displayed.savedTarget == null &&
            displayed.view.connection is SessionConnection.Closed &&
            displayed.sessionToken == null &&
            !coordinator.wasExplicitlyDisconnected()
        if (initialDemo || (firstEntry && displayed.savedTarget != null)) {
            coordinator.requestDemoSessionOpen(expectedRevision = displayed.sequence)
        }
    }

    /** A manual open request; a duplicate joins the attempt that is already running. */
    fun openSession() = coordinator.requestDemoSessionOpen(expectedRevision = _uiState.value.sequence)

    /**
     * The explicit retry action after the recovery window; a manual request is not gated by the toggle.
     *
     * The request is bound to the displayed revision: a retry that was replaced while it waited cannot start
     * a session of its own.
     */
    fun retrySession() {
        val state = _uiState.value
        if (state.awaitingAudioProfile) return
        if (state.view.connection is SessionConnection.Reconnecting) {
            coordinator.requestSessionReopen(expectedRevision = state.sequence)
        } else {
            coordinator.requestDemoSessionOpen(expectedRevision = state.sequence)
        }
    }

    /** Changes the mode to one of the options the confirmed projection offered. */
    fun setSoundMode(option: SessionModeOption) {
        runAction(
            perform = { session ->
                service.setSoundMode(
                    ModularSoundModeSetting(mode = option.mode.toBindingMode(), position = option.position),
                    sessionToken = session,
                ).toSessionWriteOutcome()
            },
            store = { state, outcome -> state.copy(lastWrite = guardOutcome(outcome)) },
        )
    }

    /** Runs the reversible mode write and keeps both typed results for the screen. */
    fun changeModeAndRestore() {
        runAction(
            perform = { session -> service.cycleSoundMode(sessionToken = session).toSessionCycle() },
            store = { state, cycle -> state.copy(cycle = guardCycle(cycle)) },
        )
    }

    /**
     * Changes the confirmed curve through a quick preset and restores it through a second one.
     *
     * Both results are the session's typed results: the restore is attempted even when the change was not
     * confirmed, because its frame may have reached the device, exactly as the CLI and the session contract
     * do. The changed curve moves one band by one decibel within the confirmed range.
     */
    fun changeEqualizerAndRestore() {
        val original = _uiState.value.snapshot?.equalizer ?: return
        if (original.availability !is SessionAvailability.Available) {
            return
        }
        val changedCurve = changedCurve(original)
        runAction(
            perform = { session ->
                val changed = service.applyQuickPreset(
                    SessionQuickPreset(mode = null, equalizer = changedCurve).toBinding(),
                    sessionToken = session,
                ).toSessionWriteOutcome()
                // The restore is decided for the same device: when the session was replaced the service
                // refuses it instead of writing the old curve to the new device.
                val restored = service.applyQuickPreset(
                    SessionQuickPreset(
                        mode = null,
                        equalizer = SessionEqualizerCurve(
                            presetId = original.presetId,
                            gainsTenths = original.gainsTenths,
                        ),
                    ).toBinding(),
                    sessionToken = session,
                ).toSessionWriteOutcome()
                SessionCycle(changed = changed, restored = restored)
            },
            store = { state, cycle -> state.copy(equalizerCycle = guardCycle(cycle)) },
        )
    }

    /** Captures the confirmed mode and curve as the quick preset to apply later. */
    fun captureQuickPreset() {
        val snapshot = _uiState.value.snapshot ?: return
        val mode = snapshot.modePosition?.let { position ->
            snapshot.modeOptions.firstOrNull { it.mode == snapshot.mode }?.copy(position = position)
        }
        val equalizer = snapshot.equalizer?.let { curve ->
            SessionEqualizerCurve(presetId = curve.presetId, gainsTenths = curve.gainsTenths)
        }
        if (mode == null && equalizer == null) {
            return
        }
        _uiState.update {
            it.copy(quickPreset = SessionQuickPreset(mode = mode, equalizer = equalizer))
        }
    }

    /** Applies the captured quick preset and keeps the session's typed result. */
    fun applyQuickPreset() {
        val preset = _uiState.value.quickPreset ?: return
        runAction(
            perform = { session ->
                service.applyQuickPreset(preset.toBinding(), sessionToken = session).toSessionWriteOutcome()
            },
            store = { state, outcome -> state.copy(quickPresetResult = guardOutcome(outcome)) },
        )
    }

    /**
     * Applies one quick preset migrated from the 1.x profile store.
     *
     * The card carries the identity of the record it displayed, so neither the model nor the revision is
     * looked up again by name and an older callback cannot apply the record the store holds now: a card
     * of another model, another session or a record version the screen no longer lists is not run at
     * all. The session writes the fields its projection expresses and reports how many stored fields
     * stay untouched. The result is the session's typed outcome, never the requested values; a result
     * that arrives after the model, session or connection was replaced is dropped instead of being
     * shown on the state the screen shows now.
     */
    fun applyStoredQuickPreset(target: StoredQuickPresetTarget) {
        val state = _uiState.value
        val model = state.snapshot?.model ?: return
        if (target.model != model ||
            target.sessionToken != state.sessionToken ||
            target.generation != state.view.generation ||
            state.storedPresetRevisions[target.name] != target.revision
        ) {
            return
        }
        // A null token stays a typed refusal of the action itself, so it is passed on to runAction.
        runAction(
            perform = {
                coordinator.presetApplications.applyStoredQuickPreset(
                    storedPresets,
                    target,
                    state.view.revision,
                    ::phoneLinkBlockedNow,
                )
            },
            store = { current, result ->
                if (result == null) return@runAction current
                val refusal = result.outcome as? SessionWriteOutcome.Rejected
                if (refusal?.reason == SessionRejection.STALE_STORED_PRESET) {
                    // Reload the displayed identities before the next attempt.
                    storedPresetsModel = null
                    loadStoredPresets(model)
                }
                current.copy(storedPresetResult = result)
            },
        )
    }

    /** Loads the migrated preset names and record revisions once per confirmed model and store update. */
    private fun loadStoredPresets(model: String) {
        if (storedPresetsModel == model) return
        storedPresetsModel = model
        val load = ++storedPresetsLoadGeneration
        viewModelScope.launch {
            val applications = coordinator.presetApplications
            val through = applications.beforeLibraryRead()
            val result = try {
                storedPresets.identities(model)
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (failure: Throwable) {
                // The list is not silently empty: an unreadable store keeps its
                // typed reason so the screen can report it next to the migration.
                StoredQuickPresetIdentities.Failed(
                    (failure as? ModularProfileStoreException)?.toStoreFailure()
                        ?: StoredQuickPresetFailure.UNEXPECTED,
                )
            }
            if (load != storedPresetsLoadGeneration || _uiState.value.snapshot?.model != model) return@launch
            val records = (result as? StoredQuickPresetIdentities.Available)?.identities.orEmpty()
            applications.reconcile(model, through) { it in records }
            _uiState.update { state ->
                // A newer read of this session, or a replaced connection, published meanwhile.
                if (load != storedPresetsLoadGeneration || state.snapshot?.model != model) return@update state
                when (result) {
                    is StoredQuickPresetIdentities.Available -> state.copy(
                        storedPresets = result.identities.map { it.name },
                        storedPresetRevisions = result.identities.associate { it.name to it.revision },
                        storedPresetsFailure = null,
                    )

                    is StoredQuickPresetIdentities.Failed -> state.copy(
                        storedPresets = emptyList(),
                        storedPresetRevisions = emptyMap(),
                        storedPresetsFailure = result.failure,
                    )
                }
            }
        }
    }

    /** Toggles the reported LDAC flag and keeps the session's typed result. */
    fun toggleLdac() {
        val ldac = _uiState.value.snapshot?.ldac ?: return
        if (ldac.availability !is SessionAvailability.Available) {
            return
        }
        runAction(
            perform = { session -> service.setLdac(!ldac.enabled, sessionToken = session).toSessionWriteOutcome() },
            store = { state, outcome -> state.copy(lastWrite = guardOutcome(outcome)) },
        )
    }

    /**
     * The explicit disconnect: cancels pending recovery attempts and releases the session.
     *
     * The request is bound to the snapshot the screen displayed, so a Disconnect of a replaced session can
     * never close the one that replaced it. The coordinator may publish a newer revision of that same
     * session between the last render and this request and refuse it as stale; while the displayed session
     * still owns the state the request is asked again against the revision the coordinator shows now, so a
     * tap is never silently dropped. A state that names another session, or none, is never re-issued.
     */
    fun closeSession() {
        if (_uiState.value.busy) {
            return
        }
        val displayed = _uiState.value
        viewModelScope.launch {
            _uiState.update {
                it.copy(
                    busy = true,
                    operationError = null,
                    cycle = null,
                    lastWrite = null,
                    equalizerCycle = null,
                    quickPreset = null,
                    quickPresetResult = null,
                    storedPresetResult = null,
                )
            }
            try {
                // Bound to the displayed snapshot: a Disconnect from a stale screen cannot close the
                // session that replaced it.
                var outcome = coordinator.disconnectSession(
                    expectedSession = displayed.sessionToken,
                    expectedRevision = displayed.sequence,
                )
                var attempts = 1
                while (outcome == DisconnectOutcome.STALE_REVISION &&
                    attempts < MAX_DISCONNECT_ATTEMPTS &&
                    displayed.sessionToken != null &&
                    coordinator.sessionState.value.sessionToken == displayed.sessionToken
                ) {
                    // The same session moved on while the request waited: the user still names that
                    // session, so it is asked again against the revision the coordinator shows now.
                    outcome = coordinator.disconnectSession(
                        expectedSession = displayed.sessionToken,
                        expectedRevision = coordinator.sessionState.value.sequence,
                    )
                    attempts += 1
                }
            } finally {
                _uiState.update { it.copy(busy = false) }
            }
        }
    }

    /**
     * Called when the screen leaves the composition.
     *
     * Deliberately does nothing: closing the screen keeps the session and its listener open, so a
     * re-entered screen shows the state it missed.
     */
    fun onScreenLeft() = Unit

    override fun onCleared() {
        phoneLinkMonitor.stop()
    }

    /**
     * Runs one setting action and keeps its typed result.
     *
     * The action, its result and its admission errors are the same shape for every setting, so this is the
     * one place that clears the previous results, guards re-entry and drops a result of a session that was
     * replaced while the write ran.
     */
    private fun <T> runAction(
        perform: suspend (ModularSessionToken?) -> T,
        store: (DemoSessionUiState, T) -> DemoSessionUiState,
    ) {
        if (_uiState.value.busy || phoneLinkBlockedNow()) {
            return
        }
        // The token is the one carried by the displayed snapshot; every write of the action is bound to it,
        // so a write decided from snapshot A is refused instead of reaching session B that replaced it.
        val displayed = _uiState.value
        val token = displayed.sessionToken
        if (token == null) {
            // No session owns the displayed snapshot: a typed refusal, not a write to whatever is open now.
            _uiState.update { it.copy(operationError = SessionOperationError.NOT_OPEN) }
            return
        }
        viewModelScope.launch {
            _uiState.update {
                it.copy(
                    busy = true,
                    operationError = null,
                    cycle = null,
                    lastWrite = null,
                    equalizerCycle = null,
                    quickPresetResult = null,
                    storedPresetResult = null,
                )
            }
            fun publish(update: (DemoSessionUiState) -> DemoSessionUiState) {
                _uiState.update { current ->
                    if (current.sameConnectionAs(displayed)) update(current) else current
                }
            }

            try {
                val result = perform(token)
                if (service.activeSessionToken == token) {
                    publish { store(it, result) }
                }
            } catch (failure: ModularServiceException) {
                publish { it.copy(operationError = failure.toSessionOperationError()) }
            } catch (_: ModularSessionNotOpenException) {
                publish { it.copy(operationError = SessionOperationError.NOT_OPEN) }
            } catch (_: ModularSessionReplacedException) {
                publish { it.copy(operationError = SessionOperationError.NOT_OPEN) }
            } finally {
                _uiState.update { it.copy(busy = false) }
            }
        }
    }

    /**
     * The live phone-link gate for the displayed state; it sees a loss that the collector has not
     * published to [DemoSessionUiState.phoneLinkBlocked] yet. It uses the coordinator's current session
     * token, as do the service, root view model and surface presenter.
     */
    private fun phoneLinkBlockedNow(): Boolean {
        val state = coordinator.sessionState.value
        val ready = state.view.connection is SessionConnection.Ready
        return phoneLinkGate.update(
            signals = phoneLinkMonitor.snapshot.value,
            address = coordinator.activeTargetAddress(),
            liveSession = ready,
            sessionToken = state.sessionToken,
            ready = ready,
        ).blocked
    }

    /** A write that completed across a phone-link loss is never presented as applied. */
    private fun guardOutcome(outcome: SessionWriteOutcome): SessionWriteOutcome =
        outcome.unconfirmedOnPhoneLinkBlock(phoneLinkBlockedNow())

    private fun guardCycle(cycle: SessionCycle): SessionCycle = cycle.copy(
        changed = guardOutcome(cycle.changed),
        restored = guardOutcome(cycle.restored),
    )

    private fun DemoSessionUiState.sameConnectionAs(other: DemoSessionUiState): Boolean =
        sessionToken == other.sessionToken && view.generation == other.view.generation &&
            snapshot?.model == other.snapshot?.model

    /** One changed curve within the confirmed range: the first band moves by one decibel when it can. */
    private fun changedCurve(equalizer: SessionEqualizer): SessionEqualizerCurve {
        val gains = equalizer.gainsTenths.toMutableList()
        if (gains.isNotEmpty()) {
            val up = gains[0] + 10
            gains[0] = if (up <= equalizer.maxGainTenths) up else gains[0] - 10
        }
        return SessionEqualizerCurve(presetId = equalizer.presetId, gainsTenths = gains)
    }

    private companion object {
        /** Bounded re-issues of an explicit Disconnect whose revision was superseded while it waited. */
        const val MAX_DISCONNECT_ATTEMPTS = 3
    }
}
