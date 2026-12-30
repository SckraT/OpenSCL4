package com.oppzippy.openscq30.features.modular

import androidx.lifecycle.SavedStateHandle
import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import com.oppzippy.openscq30.features.phonelink.FakePhoneLinkMonitor
import com.oppzippy.openscq30.lib.bindings.ModularRejection
import com.oppzippy.openscq30.lib.bindings.ModularWriteResult
import com.oppzippy.openscq30.test.MainDispatcherRule
import kotlin.time.Duration.Companion.milliseconds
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
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/**
 * Regressions of decisions that cross a session boundary.
 *
 * A setting action is decided for one device; when the device is replaced between two writes of the action
 * the restore must not reach the new device, and a lost session keeps its Retry decision when the screen is
 * reopened instead of silently starting a new attempt.
 */
class SessionReplacementTest {
    @get:Rule
    val mainDispatcherRule = MainDispatcherRule()

    private val sessions = FakeModularSessions()
    private val service = ModularDeviceService(Dispatchers.IO) { sessions() }
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val coordinator = AutoConnectCoordinator(
        session = service,
        isAutoConnectEnabled = { true },
        scope = scope,
        recoveryWindow = 250.milliseconds,
        retryDelays = listOf(50.milliseconds),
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
    fun aQueuedEqualizerRestoreNeverReachesTheNextDevice() = runBlocking {
        val viewModel = viewModel()
        awaitReady(viewModel)
        val firstBridge = sessions.last()

        firstBridge.armWriteGate()
        viewModel.changeEqualizerAndRestore()
        assertTrue(firstBridge.awaitWriteEntered())

        // The device is replaced while the change write is still inside the first session.
        coordinator.disconnectSession()
        coordinator.requestSessionOpen()
        val secondBridge = awaitNewSubscription(expectedBridges = 2)
        secondBridge.emitReady()

        firstBridge.releaseWrites(1)
        withTimeout(10.seconds) {
            viewModel.uiState.first { state -> !state.busy }
        }

        assertTrue(
            "the restore of the old device must never be sent to the new one",
            secondBridge.quickPresetWrites.isEmpty(),
        )
        assertNull(viewModel.uiState.value.equalizerCycle)
    }

    @Test
    fun aLostSessionKeepsTheRetryDecisionWhenTheScreenIsReopened() = runBlocking {
        val firstScreen = viewModel()
        awaitReady(firstScreen)
        sessions.emitFailure()

        withTimeout(10.seconds) {
            firstScreen.uiState.first { state -> state.canRetry }
        }
        val bridgesBeforeReopen = sessions.created.size

        // Reopening the screen renders the existing typed cause and must not start another attempt.
        val secondScreen = viewModel()
        withTimeout(10.seconds) {
            secondScreen.uiState.first { state -> state.canRetry }
        }
        delay(100)
        assertEquals(
            "reopening the screen must not bypass the Retry action",
            bridgesBeforeReopen,
            sessions.created.size,
        )

        secondScreen.retrySession()
        awaitNewSubscription(expectedBridges = bridgesBeforeReopen + 1)
        Unit
    }

    @Test
    fun aLateWriteResultOfAReplacedSessionIsDropped() = runBlocking {
        val viewModel = viewModel()
        awaitReady(viewModel)
        val bridge = sessions.last()

        bridge.armWriteGate()
        viewModel.toggleLdac()
        assertTrue(bridge.awaitWriteEntered())

        coordinator.disconnectSession()
        bridge.releaseWrites(1)
        withTimeout(10.seconds) {
            viewModel.uiState.first { state -> !state.busy }
        }

        assertNull(viewModel.uiState.value.lastWrite)
        assertEquals(1, bridge.ldacWrites.size)
    }

    @Test
    fun aRejectedWriteWithANewerInvalidValueIsShownNotThePreviousCycle() = runBlocking {
        val viewModel = viewModel()
        awaitReady(viewModel)
        val bridge = sessions.last()
        viewModel.changeModeAndRestore()
        withTimeout(10.seconds) { viewModel.uiState.first { it.cycle != null } }

        bridge.nextWriteResult = ModularWriteResult.Rejected(ModularRejection.INVALID_VALUE)
        viewModel.toggleLdac()
        val state = withTimeout(10.seconds) { viewModel.uiState.first { it.lastWrite != null } }

        assertNull("a new action clears the previous cycle result", state.cycle)
    }

    @Test
    fun aDisconnectOfAReplacedSessionDoesNotCloseTheNewOne() = runBlocking {
        val viewModel = viewModel()
        awaitReady(viewModel)
        val displayedA = viewModel.uiState.value
        val tokenA = requireNotNull(displayedA.sessionToken)
        val sequenceA = displayedA.sequence

        coordinator.disconnectSession()
        coordinator.requestSessionOpen()
        val bridgeB = awaitNewSubscription(expectedBridges = 2)
        bridgeB.emitReady()
        withTimeout(10.seconds) {
            while (coordinator.sessionState.value.sessionToken == tokenA) {
                delay(5)
            }
        }

        // The action of the replaced A revision is stale: it must not close the session B on screen now.
        coordinator.disconnectSession(expectedSession = tokenA, expectedRevision = sequenceA)

        assertTrue("the new session must stay open", service.isOpen)
        assertTrue(service.publishedSession.value.token != tokenA)
    }

    @Test
    fun aStaleQueuedDisconnectWithAnOldRevisionIsDropped() = runBlocking {
        val viewModel = viewModel()
        awaitReady(viewModel)
        val sequenceA = viewModel.uiState.value.sequence

        coordinator.disconnectSession()
        coordinator.requestSessionOpen()
        val bridgeB = awaitNewSubscription(expectedBridges = 2)
        bridgeB.emitReady()
        withTimeout(10.seconds) {
            while (coordinator.sessionState.value.sequence <= sequenceA) {
                delay(5)
            }
        }

        // The revision moved on while the action waited; the coordinator drops it instead of disconnecting B.
        coordinator.disconnectSession(expectedRevision = sequenceA)

        assertTrue("a stale queued disconnect must not close the newer session", service.isOpen)
    }

    @Test
    fun aDisconnectDuringRecoveryClosesTheSocketTheAttemptOpened() = runBlocking {
        val viewModel = viewModel()
        awaitReady(viewModel)
        val ready = coordinator.sessionState.value
        val tokenA = requireNotNull(ready.sessionToken)
        val bridgeA = sessions.last()

        // The recovery attempt releases A and opens B, but B never settles: the screen still shows the
        // Reconnecting state and the token of A.
        sessions.emitFailure()
        val bridgeB = awaitNewSubscription(expectedBridges = 2)
        withTimeout(10.seconds) {
            coordinator.sessionState.first { it.view.connection is SessionConnection.Reconnecting }
        }

        coordinator.disconnectSession(
            expectedSession = tokenA,
            expectedRevision = coordinator.sessionState.value.sequence,
        )

        assertFalse("the attempt socket B must be released", service.isOpen)
        assertEquals(1, bridgeB.closeCount)
        assertEquals(1, bridgeA.closeCount)
        assertTrue(coordinator.sessionState.value.view.connection is SessionConnection.Closed)
    }

    @Test
    fun anExplicitDisconnectSurvivesScreenRecreation() = runBlocking {
        val firstScreen = viewModel()
        awaitReady(firstScreen)
        firstScreen.closeSession()
        withTimeout(10.seconds) { firstScreen.uiState.first { it.isClosed } }
        val sessionsBeforeRecreation = sessions.created.size

        // A re-entered screen shows the explicit Closed state and offers Connect instead of opening on its
        // own.
        val secondScreen = viewModel()
        withTimeout(10.seconds) { secondScreen.uiState.first { it.sequence > 0 } }
        delay(250)
        assertEquals(sessionsBeforeRecreation, sessions.created.size)
        assertTrue(secondScreen.uiState.value.isClosed)

        secondScreen.openSession()
        awaitNewSubscription(expectedBridges = sessionsBeforeRecreation + 1)
        Unit
    }

    private fun viewModel(): DemoSessionViewModel = DemoSessionViewModel(
        service,
        coordinator,
        FakeStoredQuickPresetLibrary(),
        FakePhoneLinkMonitor(),
        SavedStateHandle(),
    )

    private suspend fun awaitReady(viewModel: DemoSessionViewModel) {
        val bridge = awaitNewSubscription(expectedBridges = 1)
        bridge.emitReady()
        withTimeout(10.seconds) {
            viewModel.uiState.first { it.canChangeMode }
        }
    }

    private suspend fun awaitNewSubscription(expectedBridges: Int): FakeModularSessionBridge {
        val bridge = withTimeout(10.seconds) {
            while (true) {
                val latest = sessions.created.lastOrNull()
                if (sessions.created.size >= expectedBridges && latest != null && latest.subscribeCount > 0) {
                    return@withTimeout latest
                }
                delay(5)
            }
            error("unreachable")
        }
        return bridge
    }
}
