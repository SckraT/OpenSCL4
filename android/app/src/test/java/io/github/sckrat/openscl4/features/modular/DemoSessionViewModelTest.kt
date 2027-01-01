package io.github.sckrat.openscl4.features.modular

import androidx.lifecycle.SavedStateHandle
import androidx.lifecycle.ViewModelStore
import io.github.sckrat.openscl4.features.autoconnect.AutoConnectCoordinator
import io.github.sckrat.openscl4.features.phonelink.BluetoothAccess
import io.github.sckrat.openscl4.features.phonelink.FakePhoneLinkMonitor
import io.github.sckrat.openscl4.features.phonelink.PhoneLinkSignals
import io.github.sckrat.openscl4.test.MainDispatcherRule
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
 * JVM tests of the demo screen state: the view model only observes the coordinator, and closing the
 * screen must not release the session.
 */
class DemoSessionViewModelTest {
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

    private fun newViewModel(
        monitor: FakePhoneLinkMonitor = FakePhoneLinkMonitor(),
        savedState: SavedStateHandle = SavedStateHandle(),
    ): DemoSessionViewModel =
        DemoSessionViewModel(service, coordinator, FakeStoredQuickPresetLibrary(), monitor, savedState).also {
            viewModelStore.put("session${nextViewModelKey++}", it)
        }

    @Test
    fun onlyANewDemoEntryCanReplaceAFailedSavedSelection() = runBlocking {
        // With no resolver this saved target cannot open. It must not fall back to the virtual device.
        coordinator.requestSavedDeviceOpen("00:11:22:33:44:55")
        val failed = withTimeoutOrNull(10.seconds) {
            coordinator.sessionState.first { it.view.connection is SessionConnection.Failed }
        }
        assertNotNull(requireNotNull(failed).savedTarget)
        assertFalse(service.isOpen)

        val savedState = SavedStateHandle()
        val demo = newViewModel(savedState = savedState)
        val ready = awaitState(demo) { it.canChangeMode }
        assertEquals("A3954", ready.snapshot?.model)
        assertEquals(null, coordinator.sessionState.value.savedTarget)

        // A subsequent real selection hides the demo. Restoring its destination must not replace it.
        coordinator.requestSavedDeviceOpen("00:11:22:33:44:55")
        val replaced = awaitState(demo) { it.sequence > ready.sequence && it.isClosed }
        assertFalse(replaced.isWritable)
        val restored = newViewModel(savedState = savedState)
        awaitState(restored) { it.sequence >= replaced.sequence && it.isClosed }
        assertNotNull(coordinator.sessionState.value.savedTarget)
    }

    @Test
    fun leavingTheScreenKeepsTheServiceSessionAlive() = runBlocking {
        val firstViewModel = newViewModel()
        val ready = awaitState(firstViewModel) {
            it.view.connection is SessionConnection.Ready
        }
        firstViewModel.onScreenLeft()
        assertTrue("leaving the screen must not release the session", service.isOpen)

        val secondViewModel = newViewModel()
        val reentered = awaitState(secondViewModel) {
            it.view.connection is SessionConnection.Ready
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

        val changed = cycle.changed as SessionWriteOutcome.Applied
        assertEquals(SessionMode.NORMAL, changed.snapshot.mode)
        val restored = cycle.restored as SessionWriteOutcome.Applied
        assertEquals(SessionMode.NOISE_CANCELING, restored.snapshot.mode)
        assertTrue(state.view.connection is SessionConnection.Ready)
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
        assertTrue(reopened.view.connection is SessionConnection.Ready)
        assertTrue(service.isOpen)
    }

    @Test
    fun aBlockedPhoneLinkMakesTheSessionStateReadOnly() {
        val ready = DemoSessionUiState(
            view = SessionView(
                revision = 1,
                generation = 1,
                connection = SessionConnection.Ready(snapshot().toSessionSnapshot()),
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
        viewModel: DemoSessionViewModel,
        predicate: (DemoSessionUiState) -> Boolean,
    ): DemoSessionUiState = withTimeoutOrNull(30.seconds) {
        viewModel.uiState.first(predicate)
    } ?: error(
        "state=${viewModel.uiState.value} current=${coordinator.sessionState.value} " +
            "open=${service.isOpen} published=${service.publishedSession.value}",
    )
}
