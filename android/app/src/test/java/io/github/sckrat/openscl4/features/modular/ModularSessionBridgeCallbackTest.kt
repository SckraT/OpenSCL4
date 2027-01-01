package io.github.sckrat.openscl4.features.modular

import io.github.sckrat.openscl4.lib.bindings.ModularConnection
import io.github.sckrat.openscl4.lib.bindings.ModularSessionListener
import io.github.sckrat.openscl4.lib.bindings.ModularSessionService
import io.github.sckrat.openscl4.lib.bindings.ModularSessionSubscription
import io.github.sckrat.openscl4.lib.bindings.ModularSessionView
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicReference
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test

/**
 * JVM regressions of the generated UniFFI bridge.
 *
 * The listener callback runs on the bridge's own thread, exactly like the Android callback in production,
 * and these tests call back into the generated binding from inside `onView`. Releasing the subscription
 * there used to re-enter the lock the bridge already held, so the callback and every later subscription
 * deadlocked.
 */
class ModularSessionBridgeCallbackTest {
    @Test
    fun unsubscribingFromTheListenerCallbackCompletesAndANewRegistrationReceivesRevisions() {
        val service = ModularSessionService()
        var second: ModularSessionSubscription? = null
        try {
            service.openDemo()
            await("the virtual A3954 becomes ready") {
                service.currentView().connection is ModularConnection.Ready
            }

            val released = CountDownLatch(1)
            val firstViews = CopyOnWriteArrayList<ModularSessionView>()
            val held = AtomicReference<ModularSessionSubscription?>()
            val initial = service.subscribe(
                object : ModularSessionListener {
                    override fun onView(view: ModularSessionView) {
                        firstViews.add(view)
                        val current = held.get() ?: return
                        if (held.compareAndSet(current, null)) {
                            // The callback releases its own registration before it returns.
                            current.unsubscribe()
                            released.countDown()
                        }
                    }
                },
            )
            held.set(initial)

            service.cycleSoundMode()
            assertTrue(
                "unsubscribing from inside the listener callback completes",
                released.await(10, TimeUnit.SECONDS),
            )
            val delivered = firstViews.size
            val releasedAt = service.currentView()

            // The released registration receives nothing more, including revisions published before the
            // restore of the same cycle.
            service.cycleSoundMode()
            await("the released registration misses the later revisions") {
                service.currentView().revision > releasedAt.revision
            }
            assertEquals(
                "the released registration receives no later revision",
                delivered,
                firstViews.size,
            )

            // A subsequent registration receives the cached revision and fresh ones, so the callback left no
            // stuck delivery right behind.
            val secondViews = CopyOnWriteArrayList<ModularSessionView>()
            second = service.subscribe(
                object : ModularSessionListener {
                    override fun onView(view: ModularSessionView) {
                        secondViews.add(view)
                    }
                },
            )
            assertEquals(
                "the new registration delivers its initial snapshot before subscribe returns",
                1,
                secondViews.size,
            )
            val initialRevision = secondViews[0].revision
            service.cycleSoundMode()
            val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(10)
            while (secondViews.none { view -> view.revision > initialRevision }) {
                if (System.nanoTime() >= deadline) {
                    fail("the new registration receives no later revision")
                }
                Thread.sleep(5)
            }
        } finally {
            // The first registration was released from its own callback. Unsubscribing it again here would
            // block the test thread if that callback ever regressed into the deadlock it covers.
            runCatching { second?.unsubscribe() }
            runCatching { second?.destroy() }
            runCatching { service.destroy() }
        }
    }

    private fun await(description: String, timeoutMillis: Long = 10_000, condition: () -> Boolean) {
        val deadline = System.nanoTime() + TimeUnit.MILLISECONDS.toNanos(timeoutMillis)
        while (System.nanoTime() < deadline) {
            if (condition()) {
                return
            }
            Thread.sleep(5)
        }
        fail(description)
    }
}
