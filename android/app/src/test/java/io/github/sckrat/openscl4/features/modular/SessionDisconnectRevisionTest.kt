package io.github.sckrat.openscl4.features.modular

import androidx.lifecycle.SavedStateHandle
import io.github.sckrat.openscl4.features.autoconnect.AutoConnectCoordinator
import io.github.sckrat.openscl4.features.autoconnect.DisconnectOutcome
import io.github.sckrat.openscl4.features.phonelink.FakePhoneLinkMonitor
import io.github.sckrat.openscl4.test.MainDispatcherRule
import io.mockk.coEvery
import io.mockk.coVerify
import io.mockk.every
import io.mockk.mockk
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test

/**
 * The explicit Disconnect of the screen when the coordinator moved past the revision the screen rendered.
 *
 * The request is bound to the displayed revision, so a Disconnect of a replaced session never closes the
 * session that replaced it. A newer revision of the same session may be published between the last render
 * and the request; the coordinator refuses that as stale, and the screen must ask again for the session the
 * user named instead of silently doing nothing.
 */
class SessionDisconnectRevisionTest {
    private val testDispatcher = StandardTestDispatcher()

    @get:Rule
    val mainDispatcherRule = MainDispatcherRule(testDispatcher)

    private val token = ModularSessionToken(1L)
    private val state = MutableStateFlow(readyState(sequence = 5L, token = token))
    private val coordinator = mockk<AutoConnectCoordinator>(relaxed = true)
    private val service = mockk<ModularDeviceService>(relaxed = true)

    @Test
    fun aDisconnectSupersededByANewerRevisionOfTheSameSessionIsAskedAgain() = runBlocking {
        every { coordinator.sessionState } returns state
        every { coordinator.activeTargetAddress() } returns null
        var calls = 0
        coEvery { coordinator.disconnectSession(any(), any()) } answers {
            calls += 1
            if (calls == 1) {
                // The same session published a newer revision while the request waited.
                state.value = readyState(sequence = 6L, token = token)
                DisconnectOutcome.STALE_REVISION
            } else {
                DisconnectOutcome.DISCONNECTED
            }
        }

        val viewModel = viewModel()
        pumpUntil { viewModel.uiState.value.sequence == 5L && viewModel.uiState.value.sessionToken == token }
        viewModel.closeSession()
        pumpUntil { !viewModel.uiState.value.busy }

        coVerify(exactly = 1) { coordinator.disconnectSession(expectedSession = token, expectedRevision = 5L) }
        coVerify(exactly = 1) { coordinator.disconnectSession(expectedSession = token, expectedRevision = 6L) }
        assertEquals("the stale request is asked again exactly once", 2, calls)
    }

    @Test
    fun aDisconnectOfAReplacedSessionIsNeverAskedAgain() = runBlocking {
        every { coordinator.sessionState } returns state
        every { coordinator.activeTargetAddress() } returns null
        val other = ModularSessionToken(2L)
        var calls = 0
        coEvery { coordinator.disconnectSession(any(), any()) } answers {
            calls += 1
            // Another session owns the state now.
            state.value = readyState(sequence = 6L, token = other)
            DisconnectOutcome.STALE_REVISION
        }

        val viewModel = viewModel()
        pumpUntil { viewModel.uiState.value.sequence == 5L && viewModel.uiState.value.sessionToken == token }
        viewModel.closeSession()
        pumpUntil { !viewModel.uiState.value.busy }

        coVerify(exactly = 1) { coordinator.disconnectSession(expectedSession = token, expectedRevision = 5L) }
        coVerify(exactly = 0) { coordinator.disconnectSession(expectedSession = token, expectedRevision = 6L) }
        assertEquals("a request of a replaced session is never re-issued", 1, calls)
    }

    private fun viewModel(): DemoSessionViewModel = DemoSessionViewModel(
        service,
        coordinator,
        FakeStoredQuickPresetLibrary(),
        FakePhoneLinkMonitor(),
        SavedStateHandle(),
    )

    private fun readyState(sequence: Long, token: ModularSessionToken?) = DeviceSessionState(
        sequence = sequence,
        view = readyView(revision = 1uL, generation = 1uL).toSessionView(),
        sessionToken = token,
    )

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
