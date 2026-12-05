package com.oppzippy.openscq30.features.autoconnect

import com.oppzippy.openscq30.features.modular.DISCONNECTED_FAILURE
import com.oppzippy.openscq30.features.modular.FakeModularSessions
import com.oppzippy.openscq30.features.modular.ModularDeviceService
import com.oppzippy.openscq30.features.modular.ModularPilotUiState
import com.oppzippy.openscq30.features.modular.failedView
import com.oppzippy.openscq30.features.modular.snapshot
import com.oppzippy.openscq30.features.modular.toPilotView
import com.oppzippy.openscq30.lib.bindings.ModularConnection
import com.oppzippy.openscq30.lib.bindings.ModularIoStage
import com.oppzippy.openscq30.lib.bindings.ModularSessionFailure
import com.oppzippy.openscq30.lib.bindings.ModularTransportFailure
import kotlin.coroutines.CoroutineContext
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.test.StandardTestDispatcher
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
    fun aFastDisconnectIsNotHiddenByTheStaleReadyTheAttemptCaptured() = runTest {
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
            manual.runLast()
            // The link drops immediately after the first Ready. The service's latest revision is now Failed
            // while the attempt's captured Ready is still waiting in the queue; its collector event is
            // delayed until after the outcome.
            first.emit(failedView(first.current.revision + 1uL, DISCONNECTED_FAILURE, snapshot()))
            manual.runLast()

            assertFalse(
                "a stale Ready must not be published after the session already failed",
                coordinator.sessionView.value.connection is ModularConnection.Ready,
            )
            assertTrue(coordinator.sessionView.value.connection is ModularConnection.Reconnecting)
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun aDelayedCleanupOfTheLostSessionDoesNotCloseTheRetriedSession() = runTest {
        val manual = ManualDispatcher()
        val bridges = FakeModularSessions()
        val service = ModularDeviceService(manual, bridges)
        val coordinator = AutoConnectCoordinator(
            isAutoConnectEnabled = { true },
            session = service,
            scope = backgroundScope,
        )

        coordinator.requestSessionOpen()
        runCurrent()
        manual.runAll()
        runCurrent()
        bridges.last().emitReady()
        runCurrent()
        assertTrue(isWritable(coordinator))

        // A terminal cause ends the campaign and queues the cleanup of the lost session. The cleanup runs
        // until it reaches the service and waits there for the service dispatcher.
        val lost = bridges.last()
        lost.emit(
            failedView(
                revision = lost.current.revision + 1uL,
                failure = ModularSessionFailure.Transport(
                    stage = ModularIoStage.CONNECT,
                    failure = ModularTransportFailure.ACCESS_DENIED,
                ),
                lastConfirmed = snapshot(),
            ),
        )
        runCurrent()
        assertEquals("the cleanup of the lost session is queued", 1, manual.pending())

        // A Retry starts while the old cleanup is still queued: its attempt releases the old session and
        // opens the new one before the delayed cleanup reaches the service lock.
        coordinator.requestSessionOpen()
        runCurrent()
        manual.runLast()
        runCurrent()
        manual.runLast()
        runCurrent()
        assertEquals(2, bridges.created.size)
        assertEquals("only the delayed cleanup is left", 1, manual.pending())

        manual.runAll()

        assertTrue("the delayed cleanup must not close the retried session", service.isOpen)
        assertEquals(0, bridges.last().closeCount)

        bridges.last().emitReady()
        runCurrent()
        assertTrue(isWritable(coordinator))
    }

    private fun isWritable(coordinator: AutoConnectCoordinator): Boolean =
        ModularPilotUiState(view = coordinator.sessionView.value.toPilotView()).canChangeMode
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
