package io.github.sckrat.openscl4.features.modular

import io.github.sckrat.openscl4.lib.bindings.ModularConnection
import io.github.sckrat.openscl4.lib.bindings.ModularSoundMode
import io.github.sckrat.openscl4.lib.bindings.ModularWriteResult
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import kotlin.coroutines.CoroutineContext
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExecutorCoroutineDispatcher
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.async
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Deterministic lifecycle regressions of [ModularDeviceService].
 *
 * The [FakeModularSessionBridge] lets a test emit a revision or release an operation at an exact point, so
 * each scenario controls the event order that used to race: a replaced registration's late revision, a
 * delayed initial snapshot, a reopen during the old link release, and a screen that leaves or closes during
 * a cycle.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class ModularDeviceServiceLifecycleTest {
    @Test
    fun aRevisionOfAReplacedRegistrationIsIgnored() = runBlocking {
        val first = FakeModularSessionBridge()
        val second = FakeModularSessionBridge()
        val created = AtomicInteger(0)
        val service = ModularDeviceService(Dispatchers.IO) {
            if (created.getAndIncrement() == 0) first else second
        }
        try {
            service.openSession()
            first.emitReady()
            awaitReady(service)
            val staleListener = requireNotNull(first.listener)
            service.closeSession()

            service.openSession()
            second.emitReady(revision = 5uL)
            awaitView(service) { view -> view.revision == 5uL && view.connection is ModularConnection.Ready }

            // The old session's Closed arrives only after the new session is Ready.
            staleListener.onView(closedView(revision = 99uL))
            val current = service.sessionView.value
            assertEquals(5uL, current.revision)
            assertTrue(current.connection is ModularConnection.Ready)
            assertTrue(service.isOpen)
        } finally {
            service.closeSession()
        }
    }

    @Test
    fun anInitialSnapshotArrivingAfterAFresherRevisionIsIgnored() = runBlocking {
        val bridge = FakeModularSessionBridge()
        val service = ModularDeviceService(Dispatchers.IO) { bridge }
        try {
            service.openSession()
            val registration = requireNotNull(bridge.listener)
            val initialSnapshot = bridge.currentView()

            bridge.emitReady(revision = 5uL)
            awaitView(service) { view -> view.revision == 5uL }

            // The initial snapshot is delivered late, after a fresher revision
            // of the same registration.
            registration.onView(initialSnapshot)
            val current = service.sessionView.value
            assertEquals(5uL, current.revision)
            assertTrue(current.connection is ModularConnection.Ready)
        } finally {
            service.closeSession()
        }
    }

    @Test
    fun reopeningWaitsForThePreviousCloseToReleaseTheSession() = runBlocking {
        val first = FakeModularSessionBridge()
        val second = FakeModularSessionBridge()
        val created = AtomicInteger(0)
        val service = ModularDeviceService(Dispatchers.IO) {
            val index = created.getAndIncrement()
            if (index == 0) {
                first
            } else {
                // The reopen only reaches the factory after the previous
                // session released its registration and bridge.
                assertEquals(1, first.registrationUnsubscribes)
                assertEquals(1, first.registrationDestroys)
                assertTrue(first.destroyed)
                second
            }
        }
        val closeScope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        val openScope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        try {
            service.openSession()
            first.emitReady()
            awaitReady(service)
            first.armCloseGate()

            val closing = closeScope.launch { service.closeSession() }
            assertTrue(first.awaitCloseEntered())
            val reopening = openScope.launch { service.openSession() }
            assertEquals(
                "the reopen creates no session while the old link is still being released",
                1,
                created.get(),
            )

            first.releaseClose()
            closing.join()
            reopening.join()
            assertEquals(2, created.get())
            assertEquals(1, second.openCount)
            assertTrue(service.isOpen)
        } finally {
            closeScope.cancel()
            openScope.cancel()
            service.closeSession()
        }
    }

    @Test
    fun explicitCloseReleasesTheSubscriptionAndReopeningGetsAFreshSnapshot(): Unit = runBlocking {
        val first = FakeModularSessionBridge()
        val second = FakeModularSessionBridge()
        val created = AtomicInteger(0)
        val service = ModularDeviceService(Dispatchers.IO) {
            if (created.getAndIncrement() == 0) first else second
        }
        try {
            service.openSession()
            first.emitReady(revision = 5uL)
            awaitView(service) { view -> view.revision == 5uL }

            service.closeSession()
            assertFalse(service.isOpen)
            assertEquals(0, first.activeRegistrations)
            assertEquals(1, first.registrationUnsubscribes)
            assertEquals(1, first.registrationDestroys)
            assertTrue(first.destroyed)
            assertTrue(service.sessionView.value.connection is ModularConnection.Closed)

            service.openSession()
            val fresh = service.sessionView.value
            assertTrue(
                "the reopened service publishes the new session's view instead of the cached Closed one",
                fresh.connection is ModularConnection.Connecting,
            )
            assertEquals(1uL, fresh.revision)

            second.emitReady(revision = 2uL)
            awaitView(service) { view -> view.revision == 2uL && view.connection is ModularConnection.Ready }
        } finally {
            service.closeSession()
        }
    }

    @Test
    fun aCycleAcceptedBeforeLeavingTheScreenFinishesAndReopeningKeepsOneSession() = runBlocking {
        val bridge = FakeModularSessionBridge()
        val service = ModularDeviceService(Dispatchers.IO) { bridge }
        val screen = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        val reenteredScreen = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        try {
            service.openSession()
            bridge.emitReady()
            awaitReady(service)

            bridge.armCycleGate()
            val acceptedCycle = screen.launch { service.cycleSoundMode() }
            assertTrue(bridge.awaitCycleEntered())

            // The screen leaves while the accepted cycle runs; the coroutine
            // scope that started it is cancelled, the cycle is not.
            screen.cancel()

            // A re-entered screen subscribes to the same service again.
            service.openSession()
            assertEquals(1, bridge.openCount)
            assertEquals(1, bridge.subscribeCount)

            // A second cycle from the re-entered screen waits for the accepted one.
            val reenteredCycle = reenteredScreen.launch { service.cycleSoundMode() }
            assertEquals(1, bridge.cycleCount)

            bridge.releaseCycles(2)
            withTimeout(30.seconds) { acceptedCycle.join() }
            withTimeout(30.seconds) { reenteredCycle.join() }

            assertEquals(2, bridge.finishedCycles)
            assertEquals("the accepted cycle finishes after the screen leaves", 1, bridge.maxConcurrentCycles)
            assertEquals(1, bridge.openCount)
            assertEquals(1, bridge.subscribeCount)
            assertTrue(service.isOpen)

            val finalView = awaitView(service) { view ->
                (view.connection as? ModularConnection.Ready)?.snapshot?.mode == ModularSoundMode.NOISE_CANCELING
            }
            assertEquals(
                ModularSoundMode.NOISE_CANCELING,
                (finalView.connection as ModularConnection.Ready).snapshot.mode,
            )
        } finally {
            screen.cancel()
            reenteredScreen.cancel()
            service.closeSession()
        }
    }

    @Test
    fun explicitCloseDuringAnAcceptedCycleSendsNoRestoreAndReopensFreshly() = runBlocking {
        val first = FakeModularSessionBridge()
        val second = FakeModularSessionBridge()
        val created = AtomicInteger(0)
        val service = ModularDeviceService(Dispatchers.IO) {
            if (created.getAndIncrement() == 0) first else second
        }
        val cycleScope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        val closeScope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        try {
            service.openSession()
            first.emitReady()
            awaitReady(service)
            first.armCycleGate()
            first.armCloseGate()

            val accepted = cycleScope.async { service.cycleSoundMode() }
            assertTrue(first.awaitCycleEntered())
            val closing = closeScope.async { service.closeSession() }

            // The explicit close ends the queue at the bridge before it waits for the execution right; an
            // old close waited for the cycle first, so this entry never happened until the restore was sent.
            assertTrue(
                "the explicit close reaches the bridge while the accepted cycle still holds the right",
                first.awaitCloseEntered(),
            )
            assertEquals(1, first.cycleCount)
            assertEquals(0, first.cancelledCycles)

            // The cycle reports the interruption instead of writing the restore mode.
            first.releaseCycles(1)
            val cancelled = withTimeout(30.seconds) { accepted.await() }
            assertTrue(cancelled.restored is ModularWriteResult.Rejected)
            assertEquals("the accepted cycle wrote no restore", 0, first.finishedCycles)
            assertEquals(1, first.cancelledCycles)

            first.releaseClose()
            withTimeout(30.seconds) { closing.await() }

            assertFalse(service.isOpen)
            assertTrue(service.sessionView.value.connection is ModularConnection.Closed)
            assertEquals(1, first.openCount)
            assertEquals(1, first.subscribeCount)
            assertEquals(0, first.activeRegistrations)
            assertEquals(1, first.registrationUnsubscribes)
            assertEquals(1, first.registrationDestroys)
            assertTrue(first.destroyed)

            // Reopening starts a fresh session and a fresh registration.
            service.openSession()
            second.emitReady(revision = 5uL)
            awaitView(service) { view -> view.revision == 5uL && view.connection is ModularConnection.Ready }
            assertEquals(1, second.openCount)
            assertEquals(1, second.subscribeCount)
            assertEquals(1, first.openCount)
            assertTrue(service.isOpen)
        } finally {
            cycleScope.cancel()
            closeScope.cancel()
            service.closeSession()
        }
    }

    @Test
    fun anOpenWaitingBehindAStuckCloseFailsAtTheLifecycleDeadlineAndOpensLater() = runTest {
        val first = FakeModularSessionBridge()
        val second = FakeModularSessionBridge()
        val created = AtomicInteger(0)
        val native = Executors.newSingleThreadExecutor().asCoroutineDispatcher()
        val service = ModularDeviceService(
            StandardTestDispatcher(testScheduler),
            { if (created.getAndIncrement() == 0) first else second },
            createConnector = null,
            profileStorePath = null,
            lifecycleWait = 200.milliseconds,
            lifecycleDispatcher = native,
        )
        try {
            openBeforeDeadline(service, first, native)
            first.emitReady()
            assertTrue(service.sessionView.value.connection is ModularConnection.Ready)

            first.armCloseGate()
            backgroundScope.launch { runCatching { service.closeSession() } }
            runCurrent()
            assertTrue(first.awaitCloseEntered(2_000))

            val failure = runCatching { service.openSession() }.exceptionOrNull()
            assertTrue(
                "an open waiting behind a stuck close ends in the typed lifecycle timeout",
                failure is ModularSessionLifecycleTimeoutException,
            )
            assertEquals("no second session opens while the close holds the lifecycle right", 1, created.get())

            first.releaseClose()
            assertTrue("the stuck close must finish after release", first.awaitDestroyed(2_000))
            runCurrent()
            assertFalse(service.isOpen)
            openBeforeDeadline(service, second, native)
            assertEquals(2, created.get())
            second.emitReady(revision = 5uL)
            val current = service.sessionView.value
            assertEquals(5uL, current.revision)
            assertTrue(current.connection is ModularConnection.Ready)
        } finally {
            first.releaseClose()
            native.close()
        }
    }

    @Test
    fun anOwnBlockedOpenFailsAtTheLifecycleDeadlineAndNeverPublishesASession() = runTest {
        val bridge = FakeModularSessionBridge()
        bridge.armOpenGate()
        val native = Executors.newSingleThreadExecutor().asCoroutineDispatcher()
        val service = ModularDeviceService(
            StandardTestDispatcher(testScheduler),
            { bridge },
            createConnector = null,
            profileStorePath = null,
            lifecycleWait = 200.milliseconds,
            lifecycleDispatcher = native,
        )
        try {
            val open = backgroundScope.async { runCatching { service.openSession() } }
            runCurrent()
            assertTrue(bridge.awaitOpenEntered(2_000))
            advanceTimeBy(200.milliseconds)
            runCurrent()
            val failure = open.await().exceptionOrNull()
            assertTrue(
                "an own blocked open ends in the typed lifecycle timeout",
                failure is ModularSessionLifecycleTimeoutException,
            )

            bridge.releaseOpen()
            assertTrue("the abandoned open must destroy its bridge", bridge.awaitDestroyed(2_000))
            runCurrent()
            assertFalse(service.isOpen)
            assertNull(service.publishedSession.value.token)
            assertTrue(service.sessionView.value.connection is ModularConnection.Closed)
            assertEquals(0, bridge.activeRegistrations)
            assertEquals(0, bridge.subscribeCount)
            assertEquals(0, bridge.closeCount)
        } finally {
            bridge.releaseOpen()
            native.close()
        }
    }

    @Test
    fun anOpenAbandonedByCancellationNeverPublishesASession() = runBlocking {
        val bridge = FakeModularSessionBridge()
        bridge.armOpenGate()
        val native = Executors.newSingleThreadExecutor().asCoroutineDispatcher()
        val service = ModularDeviceService(
            Dispatchers.IO,
            { bridge },
            createConnector = null,
            profileStorePath = null,
            lifecycleWait = 5.seconds,
            lifecycleDispatcher = native,
        )
        val caller = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        try {
            val opening = caller.async { service.openSession() }
            assertTrue(bridge.awaitOpenEntered(2_000))
            opening.cancel()
            withTimeout(5.seconds) { opening.join() }

            bridge.releaseOpen()
            assertTrue("the abandoned open must destroy its bridge", bridge.awaitDestroyed(2_000))
            assertFalse(service.isOpen)
            assertNull(service.publishedSession.value.token)
            assertTrue(service.sessionView.value.connection is ModularConnection.Closed)
            assertEquals(0, bridge.subscribeCount)
            assertEquals(0, bridge.activeRegistrations)
            assertEquals(0, bridge.closeCount)
            assertTrue(bridge.destroyed)
        } finally {
            bridge.releaseOpen()
            caller.cancel()
            native.close()
        }
    }

    @Test
    fun anOpenThatPublishedRightBeforeTheDeadlineIsReleased() = runBlocking {
        val bridge = FakeModularSessionBridge()
        bridge.armOpenGate()
        val native = Executors.newSingleThreadExecutor().asCoroutineDispatcher()
        val caller = HoldDispatcher()
        val lifecycleWait = 1.seconds
        val service = ModularDeviceService(
            caller,
            { bridge },
            createConnector = null,
            profileStorePath = null,
            lifecycleWait = lifecycleWait,
            lifecycleDispatcher = native,
        )
        val callerScope = CoroutineScope(SupervisorJob() + caller)
        try {
            val armedAt = System.currentTimeMillis()
            val opening = callerScope.async { runCatching { service.openSession() } }
            caller.runAll()
            assertTrue(bridge.awaitOpenEntered(2_000))
            bridge.releaseOpen()
            assertTrue(bridge.awaitSubscribed(2_000))
            assertTrue(service.isOpen)
            assertTrue(service.publishedSession.value.token != null)
            // The open completed and published its session, but its resumption is held, so the caller
            // still waits for the result it will never observe.
            awaitQueued(caller, 1, 2_000)
            // The deadline fires while the caller waits. It cancels a timeout coroutine whose continuation
            // is already queued, so it queues no dispatch of its own: the held resumption observes the
            // cancellation when the test runs it.
            awaitDeadlinePassed(armedAt, lifecycleWait.inWholeMilliseconds, marginMillis = 500L)
            caller.runAll()

            val failure = withTimeout(5.seconds) { opening.await() }.exceptionOrNull()
            assertTrue(failure is ModularSessionLifecycleTimeoutException)
            assertTrue("the deadline must release the published session", bridge.awaitDestroyed(2_000))
            assertFalse(service.isOpen)
            assertNull(service.publishedSession.value.token)
            assertEquals(1, bridge.subscribeCount)
            assertEquals(1, bridge.registrationUnsubscribes)
            assertEquals(1, bridge.registrationDestroys)
            assertEquals(1, bridge.closeCount)
            assertEquals(0, bridge.activeRegistrations)
        } finally {
            bridge.releaseOpen()
            callerScope.cancel()
            native.close()
        }
    }

    @Test
    fun anOwnBlockedCloseFailsAtTheLifecycleDeadline() = runTest {
        val bridge = FakeModularSessionBridge()
        val native = Executors.newSingleThreadExecutor().asCoroutineDispatcher()
        val service = ModularDeviceService(
            StandardTestDispatcher(testScheduler),
            { bridge },
            createConnector = null,
            profileStorePath = null,
            lifecycleWait = 200.milliseconds,
            lifecycleDispatcher = native,
        )
        try {
            openBeforeDeadline(service, bridge, native)
            bridge.emitReady()
            assertTrue(service.sessionView.value.connection is ModularConnection.Ready)

            bridge.armCloseGate()
            val closing = backgroundScope.async { runCatching { service.closeSession() } }
            runCurrent()
            assertTrue(bridge.awaitCloseEntered(2_000))
            advanceTimeBy(200.milliseconds)
            runCurrent()
            val failure = closing.await().exceptionOrNull()
            assertTrue(
                "an own blocked close ends in the typed lifecycle timeout",
                failure is ModularSessionLifecycleTimeoutException,
            )

            bridge.releaseClose()
            assertTrue("the late close must finish releasing the session", bridge.awaitDestroyed(2_000))
            runCurrent()
            assertFalse(service.isOpen)
            assertTrue(service.sessionView.value.connection is ModularConnection.Closed)
            assertEquals(0, bridge.activeRegistrations)
        } finally {
            bridge.releaseClose()
            native.close()
        }
    }

    @Test
    fun closingDuringAConnectingSessionReleasesTheSubscriptionAndBridge() = runBlocking {
        val bridge = FakeModularSessionBridge()
        val service = ModularDeviceService(Dispatchers.IO) { bridge }
        try {
            service.openSession()
            assertEquals(1, bridge.activeRegistrations)
            assertTrue(service.sessionView.value.connection is ModularConnection.Connecting)

            service.closeSession()

            assertFalse(service.isOpen)
            assertEquals(0, bridge.activeRegistrations)
            assertEquals(1, bridge.closeCount)
            assertTrue(bridge.destroyed)
            assertTrue(service.sessionView.value.connection is ModularConnection.Closed)
        } finally {
            service.closeSession()
        }
    }

    private suspend fun TestScope.openBeforeDeadline(
        service: ModularDeviceService,
        bridge: FakeModularSessionBridge,
        native: ExecutorCoroutineDispatcher,
    ) {
        val opening = backgroundScope.async { service.openSession() }
        runCurrent()
        assertTrue(bridge.awaitSubscribed(2_000))
        // The fake signals from inside subscribe. Queue a barrier on the same single thread so
        // open has posted its result before runTest can advance to the virtual deadline.
        val finished = CountDownLatch(1)
        native.executor.execute { finished.countDown() }
        assertTrue("the native open must finish", finished.await(2, TimeUnit.SECONDS))
        runCurrent()
        opening.await()
    }

    private fun awaitQueued(dispatcher: HoldDispatcher, count: Int, timeoutMillis: Long) {
        val deadline = System.currentTimeMillis() + timeoutMillis
        while (dispatcher.pending() < count) {
            assertTrue(
                "timed out waiting for $count queued dispatches",
                System.currentTimeMillis() < deadline,
            )
            Thread.sleep(10)
        }
    }

    /**
     * Waits until a deadline armed no earlier than [armedAt] with [waitMillis] has certainly fired.
     *
     * A deadline that cancels a coroutine whose continuation is already queued adds no dispatch of its own,
     * so the test cannot observe the firing itself. It waits past the deadline instead and proves that the
     * deadline fired through the typed timeout the caller reports once its held resumption runs.
     */
    private fun awaitDeadlinePassed(armedAt: Long, waitMillis: Long, marginMillis: Long) {
        val firedAt = armedAt + waitMillis + marginMillis
        while (System.currentTimeMillis() < firedAt) {
            Thread.sleep(10)
        }
    }

    private suspend fun awaitReady(service: ModularDeviceService) =
        awaitView(service) { view -> view.connection is ModularConnection.Ready }

    private suspend fun awaitView(
        service: ModularDeviceService,
        predicate: (io.github.sckrat.openscl4.lib.bindings.ModularSessionView) -> Boolean,
    ) = withTimeout(30.seconds) {
        service.sessionView.first(predicate)
    }
}

/**
 * A dispatcher that queues continuations until the test runs them.
 *
 * Holding the completed open's resumption lets the deadline fire first, so the test reaches the exact race
 * where a session was published just before the caller gave up. The deadline cancels a timeout coroutine
 * whose continuation is already queued, so it queues no dispatch of its own: the held resumption observes
 * the cancellation when the test runs it.
 */
private class HoldDispatcher : CoroutineDispatcher() {
    private val queued = ArrayDeque<Runnable>()

    override fun dispatch(context: CoroutineContext, block: Runnable) {
        synchronized(queued) {
            queued.addLast(block)
        }
    }

    fun pending(): Int = synchronized(queued) { queued.size }

    fun runAll() {
        while (true) {
            val next = synchronized(queued) { queued.removeFirstOrNull() } ?: return
            next.run()
        }
    }
}
