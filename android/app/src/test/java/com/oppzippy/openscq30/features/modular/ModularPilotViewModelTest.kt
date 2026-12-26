package com.oppzippy.openscq30.features.modular

import androidx.lifecycle.ViewModelStore
import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import com.oppzippy.openscq30.features.phonelink.BluetoothAccess
import com.oppzippy.openscq30.features.phonelink.FakePhoneLinkMonitor
import com.oppzippy.openscq30.features.phonelink.PhoneLinkSignals
import com.oppzippy.openscq30.test.MainDispatcherRule
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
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
 * JVM tests of the pilot screen state: the view model only observes the coordinator, and closing the
 * screen must not release the session.
 */
class ModularPilotViewModelTest {
    @get:Rule
    val mainDispatcherRule = MainDispatcherRule()

    private val service = ModularDeviceService()
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val coordinator = AutoConnectCoordinator(
        session = service,
        isAutoConnectEnabled = { true },
        scope = scope,
    )
    private val viewModelStore = ViewModelStore()
    private var nextViewModelKey = 0

    @After
    fun closeService() {
        viewModelStore.clear()
        runBlocking {
            coordinator.disconnectSession()
            service.closeSession()
        }
        scope.cancel()
    }

    private fun newViewModel(monitor: FakePhoneLinkMonitor = FakePhoneLinkMonitor()): ModularPilotViewModel =
        ModularPilotViewModel(service, coordinator, FakeStoredQuickPresetLibrary(), monitor).also {
            viewModelStore.put("pilot${nextViewModelKey++}", it)
        }

    @Test
    fun leavingTheScreenKeepsTheServiceSessionAlive() = runBlocking {
        val firstViewModel = newViewModel()
        val ready = awaitState(firstViewModel) {
            it.view.connection is ModularPilotConnection.Ready
        }
        firstViewModel.onScreenLeft()
        assertTrue("leaving the screen must not release the session", service.isOpen)

        val secondViewModel = newViewModel()
        val reentered = awaitState(secondViewModel) {
            it.view.connection is ModularPilotConnection.Ready
        }
        assertEquals(ready.view.revision, reentered.view.revision)
        assertTrue(service.isOpen)
    }

    @Test
    fun changeModeAndRestoreKeepsBothTypedResults() = runBlocking {
        val viewModel = newViewModel()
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
        val viewModel = newViewModel()
        awaitState(viewModel) { it.canChangeMode }

        viewModel.closeSession()
        val closed = withTimeoutOrNull(10.seconds) { viewModel.uiState.first { it.isClosed } }
        assertNotNull(
            "close did not reach the screen: serviceOpen=${service.isOpen} " +
                "sessionView=${coordinator.sessionView.value.connection} ui=${viewModel.uiState.value}",
            closed,
        )
        assertFalse(service.isOpen)

        viewModel.openSession()
        val reopened = awaitState(viewModel) { it.canChangeMode }
        assertTrue(reopened.view.connection is ModularPilotConnection.Ready)
        assertTrue(service.isOpen)
    }

    @Test
    fun aBlockedPhoneLinkMakesThePilotStateReadOnly() {
        val ready = ModularPilotUiState(
            view = ModularPilotView(
                revision = 1,
                generation = 1,
                connection = ModularPilotConnection.Ready(snapshot().toPilotSnapshot()),
            ),
            sessionToken = ModularSessionToken(1L),
        )
        assertTrue(ready.isWritable)
        assertTrue(ready.canChangeMode)

        val blocked = ready.copy(phoneLinkBlocked = true)

        assertFalse(blocked.isWritable)
        assertFalse(blocked.canChangeMode)
        assertFalse(blocked.canCaptureQuickPreset)
    }

    @Test
    fun aDemoSessionIsNotBlockedByAPhoneLinkSnapshotWithoutItsSyntheticAddress() = runBlocking {
        val monitor = FakePhoneLinkMonitor(PhoneLinkSignals(BluetoothAccess.Off))
        val viewModel = newViewModel(monitor)

        val state = awaitState(viewModel) { it.canChangeMode }

        assertFalse(state.phoneLinkBlocked)
        assertTrue(state.canChangeMode)
        assertEquals(1, monitor.startCount)
    }

    private suspend fun awaitState(
        viewModel: ModularPilotViewModel,
        predicate: (ModularPilotUiState) -> Boolean,
    ): ModularPilotUiState = withTimeoutOrNull(30.seconds) {
        viewModel.uiState.first(predicate)
    } ?: error(
        "state=${viewModel.uiState.value} pilot=${coordinator.pilotState.value} " +
            "open=${service.isOpen} published=${service.publishedSession.value}",
    )
}
