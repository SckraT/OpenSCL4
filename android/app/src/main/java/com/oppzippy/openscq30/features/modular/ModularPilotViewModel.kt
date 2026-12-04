package com.oppzippy.openscq30.features.modular

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.oppzippy.openscq30.lib.bindings.ModularServiceException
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
) {
    val isClosed: Boolean
        get() = view.connection is ModularPilotConnection.Closed

    val canChangeMode: Boolean
        get() = !busy && view.connection is ModularPilotConnection.Ready
}

/**
 * Drives the modular pilot screen.
 *
 * The session itself belongs to [ModularDeviceService], not to this view model: leaving the screen clears
 * this view model while the service keeps the session and its subscription alive.
 */
@HiltViewModel
class ModularPilotViewModel @Inject constructor(private val service: ModularDeviceService) : ViewModel() {
    private val _uiState = MutableStateFlow(ModularPilotUiState())
    val uiState: StateFlow<ModularPilotUiState> = _uiState.asStateFlow()

    init {
        viewModelScope.launch {
            service.sessionView.collect { view ->
                _uiState.update { it.copy(view = view.toPilotView()) }
            }
        }
        openSession()
    }

    /** Opens the session if the service does not already own one. */
    fun openSession() {
        if (_uiState.value.busy) {
            return
        }
        viewModelScope.launch {
            _uiState.update { it.copy(busy = true, operationError = null) }
            try {
                service.openSession()
            } catch (failure: ModularServiceException) {
                _uiState.update { it.copy(operationError = failure.toPilotOperationError()) }
            } finally {
                _uiState.update { it.copy(busy = false) }
            }
        }
    }

    /** Runs the reversible mode write and keeps both typed results for the screen. */
    fun changeModeAndRestore() {
        if (_uiState.value.busy) {
            return
        }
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
            if (cycle != null) {
                _uiState.update { it.copy(cycle = cycle) }
            }
        }
    }

    /** Releases the session and the subscription when the user ends the pilot. */
    fun closeSession() {
        if (_uiState.value.busy) {
            return
        }
        viewModelScope.launch {
            _uiState.update { it.copy(busy = true, operationError = null) }
            try {
                service.closeSession()
                _uiState.update { it.copy(cycle = null) }
            } catch (failure: ModularServiceException) {
                _uiState.update { it.copy(operationError = failure.toPilotOperationError()) }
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
}
