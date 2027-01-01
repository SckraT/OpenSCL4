package io.github.sckrat.openscl4.features.autoconnect

import io.github.sckrat.openscl4.features.modular.DISCONNECTED_FAILURE
import io.github.sckrat.openscl4.features.modular.DemoSessionUiState
import io.github.sckrat.openscl4.features.modular.FakeModularSessions
import io.github.sckrat.openscl4.features.modular.ModularDeviceService
import io.github.sckrat.openscl4.features.modular.failedView
import io.github.sckrat.openscl4.features.modular.snapshot
import io.github.sckrat.openscl4.features.modular.toSessionView
import io.github.sckrat.openscl4.lib.bindings.ModularConnection
import io.github.sckrat.openscl4.lib.bindings.ModularIoStage
import io.github.sckrat.openscl4.lib.bindings.ModularSessionFailure
import io.github.sckrat.openscl4.lib.bindings.ModularTransportFailure
import kotlin.coroutines.CoroutineContext
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Deterministic orderings of the coordinator's queue, the session service and a fake transport.
 *
 * A [ManualDispatcher] runs the coordinator's continuations only when the test asks, so the exact order of
 * "the attempt captured a revision", "the session published a newer revision" and "the queued events are
 * handled" is fixed instead of left to thread scheduling.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class AutoConnectCoordinatorOrderingTest {
    @Test
    fun aDelayedReadyNotificationDoesNotInvalidateTheDisplayedSession() = runTest {
        withQueuedReady { coordinator, manual, bridges ->
            assertTrue(manual.runLast())
            val applications = coordinator.presetApplications
            val shown = applications.current
            assertTrue(coordinator.sessionView.value.connection is ModularConnection.Ready)
            assertTrue(shown.sessionToken != null)
            manual.runAll()
            assertEquals(shown.sequence, applications.current.sequence)

            // A genuinely newer revision still advances the surface exactly once.
            bridges.last().emitReady()
            manual.runAll()
            assertEquals(shown.sequence + 1, applications.current.sequence)
        }
    }

    @Test
    fun aFastDisconnectIsNotHiddenByTheStaleReadyTheAttemptCaptured() = runTest {
        withQueuedReady { coordinator, manual, bridges ->
            // The link drops immediately after the first Ready. The service's latest revision is now Failed
            // while the attempt's captured Ready is still waiting in the queue; its collector event is
            // delayed until after the outcome.
            val first = bridges.last()
            first.emit(failedView(first.current.revision + 1uL, DISCONNECTED_FAILURE, snapshot()))
            manual.runLast()

            assertFalse(
                "a stale Ready must not be published after the session already failed",
                coordinator.sessionView.value.connection is ModularConnection.Ready,
            )
            assertTrue(coordinator.sessionView.value.connection is ModularConnection.Reconnecting)
        }
    }

    private fun TestScope.withQueuedReady(
        check: (AutoConnectCoordinator, ManualDispatcher, FakeModularSessions) -> Unit,
    ) {
        val manual = ManualDispatcher()
        val scope = CoroutineScope(SupervisorJob() + manual)
        val bridges = FakeModularSessions()
        val service = ModularDeviceService(StandardTestDispatcher(testScheduler), bridges)
        val coordinator = AutoConnectCoordinator(
            isAutoConnectEnabled = { true },
            session = service,
            scope = scope,
        )
        try {
            manual.runAll()
            coordinator.requestSessionOpen()
            manual.runAll()
            testScheduler.runCurrent()
            manual.runAll()

            val first = bridges.last()
            first.emitReady()
            // The forwarding collector and the attempt share the dispatcher: run the attempt first so it
            // captures the Ready revision and queues its outcome.
            assertTrue(manual.runLast())
            check(coordinator, manual, bridges)
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun retryWaitsForTheLateOpenOfTheExpiredAttemptToBeReleased() = runTest {
        val dispatcher = ManualDispatcher()
        val bridges = FakeModularSessions()
        val service = ModularDeviceService(dispatcher, bridges)
        val coordinator = AutoConnectCoordinator(
            isAutoConnectEnabled = { true },
            session = service,
            scope = backgroundScope,
        )

        coordinator.requestSessionOpen()
        runCurrent()
        assertEquals(1, dispatcher.pending())
        // Let the attempt's Open start before the recovery window ends, so the expired attempt owns a real
        // session whose release the retry must wait for.
        dispatcher.runAll()
        runCurrent()
        advanceTimeBy(30_001)
        runCurrent()
        assertTrue(coordinator.sessionView.value.connection is ModularConnection.Failed)

        coordinator.requestSessionOpen()
        runCurrent()
        assertEquals(
            "the retry must not open a second session before the expired one is released",
            1,
            bridges.created.size,
        )
        settle(dispatcher)

        assertEquals(2, bridges.created.size)
        assertEquals(1, bridges.created.first().closeCount)
        assertEquals(0, bridges.last().closeCount)
        bridges.last().emitReady()
        runCurrent()
        assertTrue(isWritable(coordinator))
    }

    @Test
    fun eventsQueuedDuringExplicitDisconnectCannotReopenTheReleasedSession() = runTest {
        val dispatcher = ManualDispatcher()
        val bridges = FakeModularSessions()
        val service = ModularDeviceService(dispatcher, bridges)
        val coordinator = AutoConnectCoordinator(
            isAutoConnectEnabled = { true },
            session = service,
            scope = backgroundScope,
        )

        coordinator.requestSessionOpen()
        settle(dispatcher)
        val old = bridges.last()
        old.emitReady()
        runCurrent()
        val close = backgroundScope.launch { coordinator.disconnectSession() }
        runCurrent()
        assertTrue(service.isOpen)

        old.emitReady()
        runCurrent()
        old.failCloseWith(DISCONNECTED_FAILURE)
        bridges.emitFailure()
        runCurrent()
        settle(dispatcher)

        assertTrue(close.isCompleted)
        assertEquals(1, bridges.created.size)
        assertFalse(service.isOpen)
        assertEquals(ModularConnection.Closed, coordinator.sessionView.value.connection)
    }

    @Test
    fun anExplicitCloseClearsTheFailureAfterTheLostSocketWasReleased() = runTest {
        val dispatcher = ManualDispatcher()
        val bridges = FakeModularSessions()
        val service = ModularDeviceService(dispatcher, bridges)
        val coordinator = AutoConnectCoordinator(
            isAutoConnectEnabled = { true },
            session = service,
            scope = backgroundScope,
        )
        coordinator.requestSessionOpen()
        settle(dispatcher)
        bridges.last().emitReady()
        runCurrent()

        val failure = ModularSessionFailure.Transport(ModularIoStage.CONNECT, ModularTransportFailure.ACCESS_DENIED)
        bridges.last().failCloseWith(failure)
        bridges.emitFailure(failure)
        settle(dispatcher)
        assertFalse(service.isOpen)
        assertTrue(coordinator.sessionView.value.connection is ModularConnection.Failed)

        val close = backgroundScope.launch { coordinator.disconnectSession() }
        settle(dispatcher)

        assertTrue(close.isCompleted)
        assertEquals(ModularConnection.Closed, coordinator.sessionView.value.connection)
    }

    private fun TestScope.settle(dispatcher: ManualDispatcher) {
        runCurrent()
        while (dispatcher.pending() > 0) {
            dispatcher.runAll()
            runCurrent()
        }
    }

    private fun isWritable(coordinator: AutoConnectCoordinator): Boolean =
        DemoSessionUiState(view = coordinator.sessionView.value.toSessionView()).canChangeMode
}

/**
 * A dispatcher whose queued continuations run only when the test asks.
 *
 * [runLast] runs the newest continuation, which is how a test lets the attempt act before the collector
 * that shares the dispatcher with it.
 */
private class ManualDispatcher : CoroutineDispatcher() {
    private val queued = ArrayDeque<Runnable>()

    override fun dispatch(context: CoroutineContext, block: Runnable) {
        queued.addLast(block)
    }

    fun pending(): Int = queued.size

    fun runNext(): Boolean {
        val next = queued.removeFirstOrNull() ?: return false
        next.run()
        return true
    }

    fun runLast(): Boolean {
        val next = queued.removeLastOrNull() ?: return false
        next.run()
        return true
    }

    fun runAll() {
        while (runNext()) {
            // Continuations they queue are run too.
        }
    }
}
