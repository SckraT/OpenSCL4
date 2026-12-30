package com.oppzippy.openscq30.features.modular

import androidx.lifecycle.SavedStateHandle
import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import com.oppzippy.openscq30.features.phonelink.FakePhoneLinkMonitor
import com.oppzippy.openscq30.lib.bindings.ModularConnection
import com.oppzippy.openscq30.lib.bindings.ModularRejection
import com.oppzippy.openscq30.lib.bindings.ModularWriteResult
import com.oppzippy.openscq30.test.MainDispatcherRule
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/**
 * Screen-level regressions of the typed setting actions.
 *
 * The screen renders the session's own typed result for every write; a result that arrives after the
 * session was replaced is dropped, so a late outcome of the old session cannot change the new one.
 */
class SessionSettingsTest {
    @get:Rule
    val mainDispatcherRule = MainDispatcherRule()

    private val bridge = FakeModularSessionBridge()
    private val service = ModularDeviceService(Dispatchers.IO) { bridge }
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val coordinator = AutoConnectCoordinator(
        session = service,
        isAutoConnectEnabled = { true },
        scope = scope,
    )

    @After
    fun close() {
        runBlocking {
            coordinator.disconnectSession()
            service.closeSession()
        }
        scope.cancel()
    }

    @Test
    fun aModeChangeRendersTheSessionsTypedResult() = runBlocking {
        val viewModel = viewModel()
        awaitReady(viewModel)

        viewModel.setSoundMode(SessionModeOption(SessionMode.NORMAL, 6))
        val state = awaitState(viewModel) { it.lastWrite != null }

        val applied = state.lastWrite as SessionWriteOutcome.Applied
        assertEquals(SessionMode.NORMAL, applied.snapshot.mode)
        assertEquals(1, bridge.soundModeWrites.size)
    }

    @Test
    fun aRejectedWriteIsShownWithItsTypedReason() = runBlocking {
        val viewModel = viewModel()
        awaitReady(viewModel)
        bridge.nextWriteResult = ModularWriteResult.Rejected(ModularRejection.INVALID_VALUE)

        viewModel.setSoundMode(SessionModeOption(SessionMode.NORMAL, 6))
        val state = awaitState(viewModel) { it.lastWrite != null }

        assertEquals(
            SessionWriteOutcome.Rejected(SessionRejection.INVALID_VALUE),
            state.lastWrite,
        )
    }

    @Test
    fun theLdacToggleSubmitsOneTypedWrite() = runBlocking {
        val viewModel = viewModel()
        awaitReady(viewModel)

        viewModel.toggleLdac()
        val state = awaitState(viewModel) { it.lastWrite != null }

        assertTrue(state.lastWrite is SessionWriteOutcome.Applied)
        assertEquals(listOf(true), bridge.ldacWrites)
    }

    @Test
    fun aCapturedQuickPresetIsAppliedAndItsTypedResultShown() = runBlocking {
        val viewModel = viewModel()
        awaitReady(viewModel)
        viewModel.captureQuickPreset()
        val captured = awaitState(viewModel) { it.quickPreset != null }

        assertEquals(SessionMode.NOISE_CANCELING, captured.quickPreset?.mode?.mode)
        assertEquals(10, captured.quickPreset?.equalizer?.gainsTenths?.size)

        viewModel.applyQuickPreset()
        val state = awaitState(viewModel) { it.quickPresetResult != null }
        assertTrue(state.quickPresetResult is SessionWriteOutcome.Applied)
        assertEquals(1, bridge.quickPresetWrites.size)
    }

    @Test
    fun aCapturedQuickPresetPreservesTheConfirmedAncPosition() = runBlocking {
        val viewModel = viewModel()
        awaitReady(viewModel)
        bridge.emit(readyView(revision = 100uL).copy(connection = ModularConnection.Ready(snapshot(position = 8))))
        awaitState(viewModel) { it.snapshot?.modePosition == 8 }

        viewModel.captureQuickPreset()
        viewModel.applyQuickPreset()
        awaitState(viewModel) { it.quickPresetResult != null }

        assertEquals(8, bridge.quickPresetWrites.single().soundMode?.position)
    }

    @Test
    fun theEqualizerChangeAndRestoreKeepBothTypedResults() = runBlocking {
        val viewModel = viewModel()
        awaitReady(viewModel)

        viewModel.changeEqualizerAndRestore()
        val state = awaitState(viewModel) { it.equalizerCycle != null }

        val cycle = requireNotNull(state.equalizerCycle)
        assertTrue(cycle.changed is SessionWriteOutcome.Applied)
        assertTrue(cycle.restored is SessionWriteOutcome.Applied)
        assertEquals(2, bridge.quickPresetWrites.size)
    }

    @Test
    fun aLateWriteResultOfAReplacedSessionIsDropped() = runBlocking {
        val viewModel = viewModel()
        awaitReady(viewModel)

        bridge.armWriteGate()
        viewModel.toggleLdac()
        assertTrue(bridge.awaitWriteEntered())

        // The session is closed while the write is still inside the bridge. Its result belongs to the old
        // session and must not be shown for the new one.
        coordinator.disconnectSession()
        bridge.releaseWrites(1)
        withTimeout(10.seconds) {
            viewModel.uiState.first { state -> !state.busy }
        }

        assertNull(viewModel.uiState.value.lastWrite)
        assertEquals(1, bridge.ldacWrites.size)
    }

    @Test
    fun aSingleWriteRefusalReplacesThePreviousCycleResult() = runBlocking {
        val viewModel = viewModel()
        awaitReady(viewModel)

        viewModel.changeModeAndRestore()
        awaitState(viewModel) { it.cycle != null }

        bridge.nextWriteResult = ModularWriteResult.Rejected(ModularRejection.INVALID_VALUE)
        viewModel.toggleLdac()
        val state = awaitState(viewModel) { it.lastWrite != null }

        assertNull("a new action clears the previous cycle result", state.cycle)
        assertEquals(
            SessionWriteOutcome.Rejected(SessionRejection.INVALID_VALUE),
            state.lastWrite,
        )
    }

    @Test
    fun closingTheSessionClearsTheTypedResults() = runBlocking {
        val viewModel = viewModel()
        awaitReady(viewModel)
        viewModel.captureQuickPreset()
        viewModel.toggleLdac()
        awaitState(viewModel) { it.lastWrite != null }

        viewModel.closeSession()
        val closed = awaitState(viewModel) { it.isClosed }

        assertNull(closed.lastWrite)
        assertNull(closed.quickPresetResult)
        assertNull(closed.cycle)
        assertNull(closed.equalizerCycle)
    }

    private fun viewModel(): DemoSessionViewModel = DemoSessionViewModel(
        service,
        coordinator,
        FakeStoredQuickPresetLibrary(),
        FakePhoneLinkMonitor(),
        SavedStateHandle(),
    )

    private suspend fun awaitReady(viewModel: DemoSessionViewModel) {
        withTimeout(30.seconds) {
            while (bridge.subscribeCount == 0) {
                delay(1)
            }
        }
        bridge.emitReady()
        awaitState(viewModel) { it.canChangeMode }
    }

    private suspend fun awaitState(
        viewModel: DemoSessionViewModel,
        predicate: (DemoSessionUiState) -> Boolean,
    ): DemoSessionUiState = withTimeout(30.seconds) {
        viewModel.uiState.first(predicate)
    }
}
