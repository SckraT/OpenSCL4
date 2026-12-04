package com.oppzippy.openscq30.features.modular

import com.oppzippy.openscq30.test.MainDispatcherRule
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.coroutines.withTimeoutOrNull
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/**
 * JVM tests of the pilot screen state: the view model only observes the service, and closing the screen must
 * not release the session.
 */
class ModularPilotViewModelTest {
    @get:Rule
    val mainDispatcherRule = MainDispatcherRule()

    private val service = ModularDeviceService()

    @After
    fun closeService() {
        runBlocking { service.closeSession() }
    }

    @Test
    fun leavingTheScreenKeepsTheServiceSessionAlive() = runBlocking {
        val firstViewModel = ModularPilotViewModel(service)
        val ready = awaitState(firstViewModel) {
            it.view.connection is ModularPilotConnection.Ready
        }
        firstViewModel.onScreenLeft()
        assertTrue("leaving the screen must not release the session", service.isOpen)

        val secondViewModel = ModularPilotViewModel(service)
        val reentered = awaitState(secondViewModel) {
            it.view.connection is ModularPilotConnection.Ready
        }
        assertEquals(ready.view.revision, reentered.view.revision)
        assertTrue(service.isOpen)
    }

    @Test
    fun changeModeAndRestoreKeepsBothTypedResults() = runBlocking {
        val viewModel = ModularPilotViewModel(service)
        awaitState(viewModel) { it.canChangeMode }

        viewModel.changeModeAndRestore()
        val state = awaitState(viewModel) { it.cycle != null }
        val cycle = requireNotNull(state.cycle)

        val changed = cycle.changed as ModularPilotWriteOutcome.Applied
        assertEquals(ModularPilotMode.NORMAL, changed.snapshot.mode)
        val restored = cycle.restored as ModularPilotWriteOutcome.Applied
        assertEquals(ModularPilotMode.NOISE_CANCELING, restored.snapshot.mode)
        assertTrue(state.view.connection is ModularPilotConnection.Ready)
    }

    @Test
    fun closingTheServiceClosesTheScreenAndOpeningItStartsAgain() = runBlocking {
        val viewModel = ModularPilotViewModel(service)
        awaitState(viewModel) { it.canChangeMode }

        viewModel.closeSession()
        val closed = withTimeoutOrNull(10.seconds) { viewModel.uiState.first { it.isClosed } }
        assertNotNull(
            "close did not reach the screen: serviceOpen=${service.isOpen} " +
                "sessionView=${service.sessionView.value.connection} ui=${viewModel.uiState.value}",
            closed,
        )
        assertFalse(service.isOpen)

        viewModel.openSession()
        val reopened = awaitState(viewModel) { it.canChangeMode }
        assertTrue(reopened.view.connection is ModularPilotConnection.Ready)
        assertTrue(service.isOpen)
    }

    private suspend fun awaitState(
        viewModel: ModularPilotViewModel,
        predicate: (ModularPilotUiState) -> Boolean,
    ): ModularPilotUiState = withTimeout(30.seconds) {
        viewModel.uiState.first(predicate)
    }
}
