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
import kotlin.time.Duration
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Deterministic JVM tests of the coordinator's ownership of the modular pilot session.
 *
 * The service and the coordinator run on the test scheduler, so virtual time makes the recovery window,
 * the retries and the cancellation exact. The fake bridges stand in for the virtual A3954 session: each
 * open creates a new bridge, and a test publishes the revision the session would publish.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class AutoConnectCoordinatorRecoveryTest {
    @Test
    fun duplicateManualRequestsOpenTheSessionOnce() = runTest {
        val bridges = FakeModularSessions()
        val service = newService(bridges)
        val coordinator = coordinator(service)

        coordinator.requestSessionOpen()
        coordinator.requestSessionOpen()
        coordinator.requestSessionOpen()
        runCurrent()

        assertEquals("duplicate requests must share one attempt", 1, bridges.created.size)
        assertTrue(service.isOpen)
        bridges.last().emitReady()
        runCurrent()

        assertTrue(readyState(coordinator, service))
        // A request while the session is active joins it instead of opening another one.
        coordinator.requestSessionOpen()
        runCurrent()
        assertEquals(1, bridges.created.size)
    }

    @Test
    fun aManualRequestOpensTheSessionWhileAutoConnectIsOff() = runTest {
        val bridges = FakeModularSessions()
        val service = newService(bridges)
        val coordinator = coordinator(service, autoConnect = { false })

        coordinator.requestSessionOpen()
        runCurrent()

        assertEquals(1, bridges.created.size)
        bridges.last().emitReady()
        runCurrent()
        assertTrue(readyState(coordinator, service))
    }

    @Test
    fun aSystemEventStartsOnlyWhileAutoConnectIsEnabled() = runTest {
        val disabledBridges = FakeModularSessions()
        val disabled = coordinator(newService(disabledBridges), autoConnect = { false })
        disabled.requestSessionSystemEvent()
        runCurrent()
        assertTrue("the toggle gates OS-event starts", disabledBridges.created.isEmpty())

        val enabledBridges = FakeModularSessions()
        val enabled = coordinator(newService(enabledBridges), autoConnect = { true })
        enabled.requestSessionSystemEvent()
        runCurrent()
        assertEquals(1, enabledBridges.created.size)
    }

    @Test
    fun aTypedLossStartsRecoveryWithoutAnotherSystemEvent() = runTest {
        val bridges = FakeModularSessions()
        val service = newService(bridges)
        // The toggle is off on purpose: an already active session recovers regardless of it.
        val coordinator = coordinator(service, autoConnect = { false })
        val confirmed = snapshot()

        coordinator.requestSessionOpen()
        runCurrent()
        bridges.last().emitReady()
        runCurrent()
        assertTrue(readyState(coordinator, service))

        bridges.emitFailure()
        runCurrent()

        val recovering = coordinator.sessionView.value.connection as ModularConnection.Reconnecting
        assertEquals("the last confirmed snapshot stays visible", confirmed, recovering.lastConfirmed)
        assertEquals(LOST, recovering.failure)

        assertEquals("recovery opens the next session by itself", 2, bridges.created.size)
        bridges.last().emitReady()
        runCurrent()
        assertTrue(readyState(coordinator, service))
    }

    @Test
    fun aManualRequestDuringRecoveryDoesNotOpenASecondSession() = runTest {
        val bridges = FakeModularSessions()
        val service = newService(bridges)
        val coordinator = coordinator(service)

        coordinator.requestSessionOpen()
        runCurrent()
        bridges.last().emitReady()
        runCurrent()

        bridges.emitFailure()
        runCurrent()
        assertTrue(coordinator.sessionView.value.connection is ModularConnection.Reconnecting)
        // The recovery attempt starts at once and is the only one running.
        assertEquals(2, bridges.created.size)

        // A second manual request joins the recovery instead of starting a parallel attempt.
        coordinator.requestSessionOpen()
        runCurrent()
        assertEquals(2, bridges.created.size)

        // A failed recovery attempt is retried after the first backoff delay, still one attempt at a time.
        bridges.emitFailure()
        runCurrent()
        assertEquals(2, bridges.created.size)
        advanceTimeBy(RETRY_DELAY)
        runCurrent()
        assertEquals(3, bridges.created.size)
    }

    @Test
    fun theRecoveryWindowEndsWithTheTypedCauseAndRetryOpensAgain() = runTest {
        val bridges = FakeModularSessions()
        val service = newService(bridges)
        val coordinator = coordinator(service)
        val confirmed = snapshot()

        coordinator.requestSessionOpen()
        runCurrent()
        bridges.last().emitReady()
        runCurrent()

        bridges.emitFailure()
        runCurrent()
        assertTrue(coordinator.sessionView.value.connection is ModularConnection.Reconnecting)

        // The window is observed over the first retry: the attempt it starts never settles.
        advanceTimeBy(WINDOW)
        runCurrent()

        val failed = coordinator.sessionView.value.connection as ModularConnection.Failed
        assertEquals(LOST, failed.failure)
        assertEquals(confirmed, failed.lastConfirmed)
        assertFalse("writes must wait for a fresh synchronization", isWritable(coordinator))
        val attemptsAtTimeout = bridges.created.size
        runCurrent()
        assertEquals("no attempt starts after the window", attemptsAtTimeout, bridges.created.size)

        // The explicit Retry action starts a new campaign; a fresh synchronization makes writes available.
        coordinator.requestSessionOpen()
        runCurrent()
        assertEquals(attemptsAtTimeout + 1, bridges.created.size)
        bridges.last().emitReady()
        runCurrent()
        assertTrue(isWritable(coordinator))
    }

    @Test
    fun aTerminalCauseEndsTheRecoveryWithoutRetrying() = runTest {
        val bridges = FakeModularSessions()
        val service = newService(bridges)
        val coordinator = coordinator(service)

        coordinator.requestSessionOpen()
        runCurrent()
        bridges.last().emitReady()
        runCurrent()

        val denied = ModularSessionFailure.Transport(
            stage = ModularIoStage.CONNECT,
            failure = ModularTransportFailure.ACCESS_DENIED,
        )
        bridges.emitFailure(failure = denied)
        runCurrent()

        val failed = coordinator.sessionView.value.connection as ModularConnection.Failed
        assertEquals(denied, failed.failure)
        val attempts = bridges.created.size
        advanceTimeBy(WINDOW * 2)
        runCurrent()
        assertEquals(attempts, bridges.created.size)
    }

    @Test
    fun aLateRevisionOfTheReplacedSessionIsIgnored() = runTest {
        val bridges = FakeModularSessions()
        val service = newService(bridges)
        val coordinator = coordinator(service)

        coordinator.requestSessionOpen()
        runCurrent()
        val first = bridges.last()
        first.emitReady()
        runCurrent()

        bridges.emitFailure()
        runCurrent()
        assertEquals(2, bridges.created.size)
        bridges.last().emitReady()
        runCurrent()
        assertTrue(isWritable(coordinator))

        // The replaced session reports a failure after the new session confirmed its state.
        val staleListener = requireNotNull(first.listener)
        staleListener.onView(
            failedView(
                revision = first.current.revision + 10uL,
                failure = LOST,
                lastConfirmed = snapshot(),
            ),
        )
        runCurrent()

        assertTrue("a late event cannot move the recovered session back", isWritable(coordinator))
        assertEquals(2, bridges.created.size)
    }

    @Test
    fun anExplicitDisconnectCancelsARecovery() = runTest {
        val bridges = FakeModularSessions()
        val service = newService(bridges)
        val coordinator = coordinator(service)

        coordinator.requestSessionOpen()
        runCurrent()
        bridges.last().emitReady()
        runCurrent()

        bridges.emitFailure()
        runCurrent()
        assertTrue(coordinator.sessionView.value.connection is ModularConnection.Reconnecting)

        coordinator.disconnectSession()
        runCurrent()

        assertFalse(service.isOpen)
        assertTrue(coordinator.sessionView.value.connection is ModularConnection.Closed)
        val attempts = bridges.created.size
        advanceTimeBy(WINDOW * 2)
        runCurrent()
        assertEquals("an explicit disconnect stops pending attempts", attempts, bridges.created.size)
    }

    @Test
    fun anExplicitDisconnectCancelsAnOpeningAttempt() = runTest {
        val bridges = FakeModularSessions()
        val service = newService(bridges)
        val coordinator = coordinator(service)

        coordinator.requestSessionOpen()
        runCurrent()
        assertEquals(1, bridges.created.size)
        assertTrue(service.isOpen)

        coordinator.disconnectSession()
        runCurrent()

        assertFalse(service.isOpen)
        assertTrue(coordinator.sessionView.value.connection is ModularConnection.Closed)
        // The canceled attempt never published its connecting session as ready.
        bridges.last().emitReady()
        runCurrent()
        assertTrue(coordinator.sessionView.value.connection is ModularConnection.Closed)
    }

    @Test
    fun theSessionRecoversWithoutAScreenUntilTheWindowEnds() = runTest {
        val bridges = FakeModularSessions()
        val service = newService(bridges)
        val coordinator = coordinator(service)

        coordinator.requestSessionOpen()
        runCurrent()
        bridges.last().emitReady()
        runCurrent()

        // No screen exists to ask again; recovery is driven by the typed loss alone.
        bridges.emitFailure()
        runCurrent()
        assertEquals(2, bridges.created.size)
        assertTrue(coordinator.sessionView.value.connection is ModularConnection.Reconnecting)

        advanceTimeBy(WINDOW)
        runCurrent()
        assertTrue(coordinator.sessionView.value.connection is ModularConnection.Failed)
    }

    @Test
    fun theAttemptAfterALossOpensTheNextSessionAfterTheTypedReleaseCause() = runTest {
        val bridges = FakeModularSessions()
        val service = newService(bridges)
        val coordinator = coordinator(service)

        coordinator.requestSessionOpen()
        runCurrent()
        bridges.last().emitReady()
        runCurrent()

        // The bridge releases a lost session before it reports the original cause as a typed close failure.
        bridges.last().failCloseWith(LOST)
        bridges.emitFailure()
        runCurrent()

        // The attempt after the loss must still reach openSession; aborting at the release would leave the
        // recovery without a new session.
        assertEquals(2, bridges.created.size)
        assertTrue(service.isOpen)

        bridges.last().emitReady()
        runCurrent()
        assertTrue(readyState(coordinator, service))
    }

    @Test
    fun aFailedOpenAfterATypedReleaseKeepsTheOriginalCause() = runTest {
        val bridges = FakeModularSessions()
        val service = newService(bridges)
        val coordinator = coordinator(service)

        coordinator.requestSessionOpen()
        runCurrent()
        bridges.last().emitReady()
        runCurrent()

        bridges.last().failCloseWith(LOST)
        bridges.failNextOpen(IllegalStateException("the bridge cannot open the new session"))
        bridges.emitFailure()
        runCurrent()

        val recovering = coordinator.sessionView.value.connection as ModularConnection.Reconnecting
        assertEquals(
            "the typed disconnect cause must not be replaced by the generic connect cause",
            LOST,
            recovering.failure,
        )

        advanceTimeBy(WINDOW)
        runCurrent()
        val failed = coordinator.sessionView.value.connection as ModularConnection.Failed
        assertEquals(LOST, failed.failure)
    }

    private fun TestScope.newService(bridges: FakeModularSessions) =
        ModularDeviceService(StandardTestDispatcher(testScheduler), bridges)

    private fun TestScope.coordinator(
        service: ModularDeviceService,
        autoConnect: () -> Boolean = { true },
        window: Duration = WINDOW,
    ) = AutoConnectCoordinator(
        isAutoConnectEnabled = autoConnect,
        session = service,
        scope = backgroundScope,
        recoveryWindow = window,
    )

    private fun readyState(coordinator: AutoConnectCoordinator, service: ModularDeviceService): Boolean =
        coordinator.sessionView.value.connection is ModularConnection.Ready &&
            service.sessionView.value.connection is ModularConnection.Ready

    private fun isWritable(coordinator: AutoConnectCoordinator): Boolean =
        ModularPilotUiState(view = coordinator.sessionView.value.toPilotView()).canChangeMode

    private companion object {
        val WINDOW = 30.seconds

        /** The first delay of the recovery schedule; the attempt after a loss starts immediately. */
        val RETRY_DELAY = 1.seconds

        val LOST = DISCONNECTED_FAILURE
    }
}
