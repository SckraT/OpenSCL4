package io.github.sckrat.openscl4.features.modular

import androidx.lifecycle.SavedStateHandle
import io.github.sckrat.openscl4.features.autoconnect.AutoConnectCoordinator
import io.github.sckrat.openscl4.features.phonelink.FakePhoneLinkMonitor
import io.github.sckrat.openscl4.lib.bindings.ModularSoundMode
import io.github.sckrat.openscl4.test.MainDispatcherRule
import io.mockk.every
import io.mockk.mockk
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.withTimeout
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/**
 * The screen action is bound to the snapshot the user saw.
 *
 * The displayed state carries its session token; an action decided from that snapshot must never reach a
 * session that replaced it, and a displayed snapshot without a session is a typed refusal instead of a
 * write to whatever is open now.
 */
class SessionStaleSnapshotTest {
    private val testDispatcher = StandardTestDispatcher()

    @get:Rule
    val mainDispatcherRule = MainDispatcherRule(testDispatcher)

    private val sessions = FakeModularSessions()
    private val service = ModularDeviceService(Dispatchers.IO) { sessions() }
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
    fun aWriteDecidedFromAStaleSnapshotNeverReachesTheNewSession() = runBlocking {
        // Control exactly when the display catches up to the real coordinator. The refusal
        // belongs on A while it is still displayed, and must disappear on transition to B.
        coordinator.requestSessionOpen()
        val bridgeA = sessions.awaitNewSubscription(expectedBridges = 1)
        bridgeA.emitReady()
        val display = MutableStateFlow(awaitReadySession())
        val delayedCoordinator = mockk<AutoConnectCoordinator>(relaxed = true)
        every { delayedCoordinator.sessionState } returns display
        val viewModel =
            DemoSessionViewModel(
                service,
                delayedCoordinator,
                FakeStoredQuickPresetLibrary(),
                FakePhoneLinkMonitor(),
                SavedStateHandle(),
            )
        pumpUntil { viewModel.uiState.value.canChangeMode }
        val displayedA = viewModel.uiState.value
        val tokenA = requireNotNull(displayedA.sessionToken)

        // Let the coordinator own the replacement while the screen still displays A and its token.
        coordinator.disconnectSession()
        coordinator.requestSessionOpen()
        val bridgeB = sessions.awaitNewSubscription(expectedBridges = 2)
        bridgeB.emitReady()
        val readyB = awaitReadySession()
        val tokenB = requireNotNull(readyB.sessionToken)
        assertTrue(tokenB != tokenA)
        assertEquals(tokenA, viewModel.uiState.value.sessionToken)

        viewModel.setSoundMode(requireNotNull(displayedA.snapshot?.modeOptions?.firstOrNull()))
        pumpUntil { viewModel.uiState.value.operationError != null || viewModel.uiState.value.lastWrite != null }

        assertTrue(
            "a write of the displayed A snapshot must never reach the new session",
            bridgeB.soundModeWrites.isEmpty(),
        )
        assertEquals(SessionOperationError.NOT_OPEN, viewModel.uiState.value.operationError)
        assertTrue(bridgeA.soundModeWrites.isEmpty())

        display.value = readyB
        pumpUntil { viewModel.uiState.value.sessionToken == tokenB }
        assertNull(viewModel.uiState.value.operationError)
        assertNull(viewModel.uiState.value.lastWrite)
    }

    @Test
    fun aDisplayedSnapshotWithoutASessionTokenIsATypedRefusal() = runBlocking {
        val readyView = readyView(
            revision = 1uL,
            generation = 1uL,
            mode = io.github.sckrat.openscl4.lib.bindings.ModularSoundMode.NORMAL,
        )
            .toSessionView()
        val mockedCoordinator = mockk<AutoConnectCoordinator>(relaxed = true)
        every { mockedCoordinator.sessionState } returns MutableStateFlow(
            DeviceSessionState(sequence = 5L, view = readyView, sessionToken = null),
        )
        val viewModel =
            DemoSessionViewModel(
                service,
                mockedCoordinator,
                FakeStoredQuickPresetLibrary(),
                FakePhoneLinkMonitor(),
                SavedStateHandle(),
            )
        pumpUntil { viewModel.uiState.value.canChangeMode }
        val option = requireNotNull(viewModel.uiState.value.snapshot?.modeOptions?.firstOrNull())

        viewModel.setSoundMode(option)
        pumpUntil { viewModel.uiState.value.operationError != null || viewModel.uiState.value.lastWrite != null }

        assertEquals(SessionOperationError.NOT_OPEN, viewModel.uiState.value.operationError)
        assertTrue("a null token must not send a command", sessions.created.isEmpty())
    }

    private suspend fun awaitReadySession(): DeviceSessionState = withTimeout(10.seconds) {
        val token = requireNotNull(service.publishedSession.value.token)
        coordinator.sessionState.first { it.sessionToken == token && it.view.connection is SessionConnection.Ready }
    }

    /** Runs the queued view-model work until [predicate] holds. */
    private suspend fun pumpUntil(predicate: () -> Boolean) = withTimeout(10.seconds) {
        while (true) {
            testDispatcher.scheduler.advanceUntilIdle()
            if (predicate()) {
                return@withTimeout
            }
            delay(5)
        }
    }
}
