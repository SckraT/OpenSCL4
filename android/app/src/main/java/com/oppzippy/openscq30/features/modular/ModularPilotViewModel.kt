package com.oppzippy.openscq30.features.modular

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import com.oppzippy.openscq30.lib.bindings.ModularServiceException
import com.oppzippy.openscq30.lib.bindings.ModularSoundModeSetting
import dagger.hilt.android.lifecycle.HiltViewModel
import javax.inject.Inject
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** State the modular pilot screen renders. */
data class ModularPilotUiState(
    val view: ModularPilotView = ModularPilotView(
        revision = 0,
        generation = 0,
        connection = ModularPilotConnection.Closed,
    ),
    val busy: Boolean = false,
    val cycle: ModularPilotCycle? = null,
    val operationError: ModularPilotOperationError? = null,
    /** The result of the last single-field write: mode, LDAC or quick preset. */
    val lastWrite: ModularPilotWriteOutcome? = null,
    /** The quick preset captured from the confirmed state, if the user captured one. */
    val quickPreset: ModularPilotQuickPreset? = null,
    /** The session's typed result of applying [quickPreset]. */
    val quickPresetResult: ModularPilotWriteOutcome? = null,
    /** Both writes of the change-and-restore equalizer action. */
    val equalizerCycle: ModularPilotCycle? = null,
) {
    val isClosed: Boolean
        get() = view.connection is ModularPilotConnection.Closed

    /** The recovery window ended or a terminal cause arrived: the screen offers the existing Retry action. */
    val canRetry: Boolean
        get() = view.connection is ModularPilotConnection.Failed

    /** The confirmed snapshot the screen displays, retained through link loss. */
    val snapshot: ModularPilotSnapshot?
        get() = when (val connection = view.connection) {
            is ModularPilotConnection.Ready -> connection.snapshot
            is ModularPilotConnection.Reconnecting -> connection.lastConfirmed
            is ModularPilotConnection.ReadOnly -> connection.lastConfirmed
            is ModularPilotConnection.Failed -> connection.lastConfirmed
            else -> null
        }

    /** A write is admitted only on a fresh confirmed state of this connection. */
    val isWritable: Boolean
        get() = !busy && view.connection is ModularPilotConnection.Ready

    val canChangeMode: Boolean
        get() = isWritable && snapshot?.modeAvailability is ModularPilotAvailability.Available &&
            snapshot?.modeOptions?.isNotEmpty() == true

    val canChangeEqualizer: Boolean
        get() = isWritable && snapshot?.equalizer?.availability is ModularPilotAvailability.Available

    val canToggleLdac: Boolean
        get() = isWritable && snapshot?.ldac?.availability is ModularPilotAvailability.Available

    val canApplyQuickPreset: Boolean
        get() = isWritable && quickPreset != null &&
            snapshot?.capabilities?.quickPresetWrite == true

    val canCaptureQuickPreset: Boolean
        get() = !busy && view.connection is ModularPilotConnection.Ready && snapshot != null
}

/**
 * Drives the existing modular pilot screen.
 *
 * The session itself belongs to [ModularDeviceService]; opening and reopening it belong to
 * [AutoConnectCoordinator], so a manual open, an OS event and a typed session loss share one queue and the
 * screen only renders the existing connection states. The screen consumes the coordinator's single shared
 * [AutoConnectCoordinator.pilotView] flow: leaving the screen clears this view model while the service keeps
 * the session and its subscription alive.
 *
 * Every setting action hands the session's typed result back to the screen instead of assuming the
 * requested value was applied. A result of a session that was replaced while the write ran is dropped, so a
 * late outcome of the old session can never change the new one's state.
 */
@HiltViewModel
class ModularPilotViewModel @Inject constructor(
    private val service: ModularDeviceService,
    private val coordinator: AutoConnectCoordinator,
    presenter: ModularPilotSurfacePresenter,
) : ViewModel() {
    private val _uiState = MutableStateFlow(ModularPilotUiState())
    val uiState: StateFlow<ModularPilotUiState> = _uiState.asStateFlow()

    init {
        // The system surfaces (notification, widget, LDAC tile) start from the same shared state flow as the
        // screen and keep it after the screen is left.
        presenter.ensureStarted()
        viewModelScope.launch {
            coordinator.pilotView.collect { view ->
                _uiState.update { state ->
                    // A late revision of a replaced session is not this screen's state.
                    if (view.generation < state.view.generation) {
                        state
                    } else {
                        state.copy(view = view)
                    }
                }
            }
        }
        coordinator.requestSessionOpen()
    }

    /** A manual open request; a duplicate joins the attempt that is already running. */
    fun openSession() = coordinator.requestSessionOpen()

    /** The explicit retry action after the recovery window; a manual request is not gated by the toggle. */
    fun retrySession() = coordinator.requestSessionOpen()

    /** Changes the mode to one of the options the confirmed projection offered. */
    fun changeMode(option: ModularPilotModeOption) {
        if (_uiState.value.busy) {
            return
        }
        val token = service.activeSessionToken
        viewModelScope.launch {
            _uiState.update { it.copy(busy = true, operationError = null) }
            val outcome = try {
                service.setSoundMode(
                    ModularSoundModeSetting(mode = option.mode.toBindingMode(), position = option.position),
                ).toPilotWriteOutcome()
            } catch (failure: ModularServiceException) {
                _uiState.update { it.copy(operationError = failure.toPilotOperationError()) }
                null
            } catch (_: ModularSessionNotOpenException) {
                _uiState.update { it.copy(operationError = ModularPilotOperationError.NOT_OPEN) }
                null
            } finally {
                _uiState.update { it.copy(busy = false) }
            }
            if (outcome != null && service.activeSessionToken == token) {
                _uiState.update { it.copy(lastWrite = outcome) }
            }
        }
    }

    /** Runs the reversible mode write and keeps both typed results for the screen. */
    fun changeModeAndRestore() {
        if (_uiState.value.busy) {
            return
        }
        val token = service.activeSessionToken
        viewModelScope.launch {
            _uiState.update { it.copy(busy = true, operationError = null, cycle = null) }
            val cycle = try {
                service.cycleSoundMode().toPilotCycle()
            } catch (failure: ModularServiceException) {
                _uiState.update { it.copy(operationError = failure.toPilotOperationError()) }
                null
            } catch (_: ModularSessionNotOpenException) {
                _uiState.update { it.copy(operationError = ModularPilotOperationError.NOT_OPEN) }
                null
            } finally {
                _uiState.update { it.copy(busy = false) }
            }
            if (cycle != null && service.activeSessionToken == token) {
                _uiState.update { it.copy(cycle = cycle) }
            }
        }
    }

    /**
     * Changes the confirmed curve through a quick preset and restores it through a second one.
     *
     * Both results are the session's typed results: the restore is attempted even when the change was not
     * confirmed, because its frame may have reached the device, exactly as the CLI and the session contract
     * do. The changed curve moves one band by one decibel within the confirmed range.
     */
    fun changeEqualizerAndRestore() {
        if (_uiState.value.busy) {
            return
        }
        val token = service.activeSessionToken
        val original = _uiState.value.snapshot?.equalizer ?: return
        if (original.availability !is ModularPilotAvailability.Available) {
            return
        }
        val changedCurve = changedCurve(original)
        viewModelScope.launch {
            _uiState.update { it.copy(busy = true, operationError = null, equalizerCycle = null) }
            val cycle = try {
                val changed = service.applyQuickPreset(
                    ModularPilotQuickPreset(mode = null, equalizer = changedCurve).toBinding(),
                ).toPilotWriteOutcome()
                val restored = service.applyQuickPreset(
                    ModularPilotQuickPreset(
                        mode = null,
                        equalizer = ModularPilotEqualizerCurve(
                            presetId = original.presetId,
                            gainsTenths = original.gainsTenths,
                        ),
                    ).toBinding(),
                ).toPilotWriteOutcome()
                ModularPilotCycle(changed = changed, restored = restored)
            } catch (failure: ModularServiceException) {
                _uiState.update { it.copy(operationError = failure.toPilotOperationError()) }
                null
            } catch (_: ModularSessionNotOpenException) {
                _uiState.update { it.copy(operationError = ModularPilotOperationError.NOT_OPEN) }
                null
            } finally {
                _uiState.update { it.copy(busy = false) }
            }
            if (cycle != null && service.activeSessionToken == token) {
                _uiState.update { it.copy(equalizerCycle = cycle) }
            }
        }
    }

    /** Captures the confirmed mode and curve as the quick preset to apply later. */
    fun captureQuickPreset() {
        val snapshot = _uiState.value.snapshot ?: return
        val mode = snapshot.modeOptions.firstOrNull { it.mode == snapshot.mode }
        val equalizer = snapshot.equalizer?.let { curve ->
            ModularPilotEqualizerCurve(presetId = curve.presetId, gainsTenths = curve.gainsTenths)
        }
        if (mode == null && equalizer == null) {
            return
        }
        _uiState.update {
            it.copy(quickPreset = ModularPilotQuickPreset(mode = mode, equalizer = equalizer))
        }
    }

    /** Applies the captured quick preset and keeps the session's typed result. */
    fun applyQuickPreset() {
        if (_uiState.value.busy) {
            return
        }
        val preset = _uiState.value.quickPreset ?: return
        val token = service.activeSessionToken
        viewModelScope.launch {
            _uiState.update { it.copy(busy = true, operationError = null) }
            val outcome = try {
                service.applyQuickPreset(preset.toBinding()).toPilotWriteOutcome()
            } catch (failure: ModularServiceException) {
                _uiState.update { it.copy(operationError = failure.toPilotOperationError()) }
                null
            } catch (_: ModularSessionNotOpenException) {
                _uiState.update { it.copy(operationError = ModularPilotOperationError.NOT_OPEN) }
                null
            } finally {
                _uiState.update { it.copy(busy = false) }
            }
            if (outcome != null && service.activeSessionToken == token) {
                _uiState.update { it.copy(quickPresetResult = outcome) }
            }
        }
    }

    /** Toggles the reported LDAC flag and keeps the session's typed result. */
    fun toggleLdac() {
        val ldac = _uiState.value.snapshot?.ldac ?: return
        if (_uiState.value.busy || ldac.availability !is ModularPilotAvailability.Available) {
            return
        }
        val token = service.activeSessionToken
        viewModelScope.launch {
            _uiState.update { it.copy(busy = true, operationError = null) }
            val outcome = try {
                service.setLdac(!ldac.enabled).toPilotWriteOutcome()
            } catch (failure: ModularServiceException) {
                _uiState.update { it.copy(operationError = failure.toPilotOperationError()) }
                null
            } catch (_: ModularSessionNotOpenException) {
                _uiState.update { it.copy(operationError = ModularPilotOperationError.NOT_OPEN) }
                null
            } finally {
                _uiState.update { it.copy(busy = false) }
            }
            if (outcome != null && service.activeSessionToken == token) {
                _uiState.update { it.copy(lastWrite = outcome) }
            }
        }
    }

    /** The explicit disconnect: cancels pending recovery attempts and releases the session. */
    fun closeSession() {
        if (_uiState.value.busy) {
            return
        }
        viewModelScope.launch {
            _uiState.update { it.copy(busy = true, operationError = null) }
            try {
                coordinator.disconnectSession()
                _uiState.update { it.copy(cycle = null, equalizerCycle = null, quickPreset = null) }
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

    /** One changed curve within the confirmed range: the first band moves by one decibel when it can. */
    private fun changedCurve(equalizer: ModularPilotEqualizer): ModularPilotEqualizerCurve {
        val gains = equalizer.gainsTenths.toMutableList()
        if (gains.isNotEmpty()) {
            val up = gains[0] + 10
            gains[0] = if (up <= equalizer.maxGainTenths) up else gains[0] - 10
        }
        return ModularPilotEqualizerCurve(presetId = equalizer.presetId, gainsTenths = gains)
    }
}
