package com.oppzippy.openscq30.features.modular

import com.oppzippy.openscq30.lib.bindings.ModularConnection
import com.oppzippy.openscq30.lib.bindings.ModularSoundMode
import java.util.concurrent.atomic.AtomicInteger
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Deterministic lifecycle regressions of [ModularDeviceService].
 *
 * The [FakeModularSessionBridge] lets a test emit a revision or release an operation at an exact point, so
 * each scenario controls the event order that used to race: a replaced registration's late revision, a
 * delayed initial snapshot, a reopen during the old link release, and a screen that leaves during a cycle.
 */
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

    private suspend fun awaitReady(service: ModularDeviceService) =
        awaitView(service) { view -> view.connection is ModularConnection.Ready }

    private suspend fun awaitView(
        service: ModularDeviceService,
        predicate: (com.oppzippy.openscq30.lib.bindings.ModularSessionView) -> Boolean,
    ) = withTimeout(30.seconds) {
        service.sessionView.first(predicate)
    }
}
