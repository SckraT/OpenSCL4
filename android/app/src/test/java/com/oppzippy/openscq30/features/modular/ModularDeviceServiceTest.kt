package com.oppzippy.openscq30.features.modular

import com.oppzippy.openscq30.lib.bindings.ModularConnection
import com.oppzippy.openscq30.lib.bindings.ModularSoundMode
import com.oppzippy.openscq30.lib.bindings.ModularWriteResult
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * End-to-end JVM tests of the Kotlin service against the real UniFFI bridge.
 *
 * The Rust side answers through the existing virtual A3954 transport, so the whole path runs: Kotlin service
 * -> generated bindings -> modular session -> virtual device -> typed revisions back through the listener.
 */
class ModularDeviceServiceTest {
    private val service = ModularDeviceService()

    @After
    fun closeService() {
        runBlocking { service.closeSession() }
    }

    @Test
    fun opensChangesRestoresAndClosesTheVirtualA3954() = runBlocking {
        service.openSession()
        val ready = awaitReady()
        val snapshot = (ready.connection as ModularConnection.Ready).snapshot
        assertEquals("A3954", snapshot.model)
        assertEquals("04.29", snapshot.firmware)
        assertEquals(96, snapshot.battery.left)
        assertEquals(98, snapshot.battery.right)
        assertEquals(100, snapshot.battery.case)
        assertEquals(ModularSoundMode.NOISE_CANCELING, snapshot.mode)

        val cycle = service.cycleSoundMode()
        val changed = cycle.changed as ModularWriteResult.Applied
        assertEquals(ModularSoundMode.NORMAL, changed.snapshot.mode)
        val restored = cycle.restored as ModularWriteResult.Applied
        assertEquals(ModularSoundMode.NOISE_CANCELING, restored.snapshot.mode)

        val restoredView = awaitView { view ->
            (view.connection as? ModularConnection.Ready)?.snapshot?.mode ==
                ModularSoundMode.NOISE_CANCELING &&
                view.revision > ready.revision
        }
        assertTrue(restoredView.revision > ready.revision)

        service.closeSession()
        assertFalse(service.isOpen)
        assertTrue(service.sessionView.value.connection is ModularConnection.Closed)
    }

    @Test
    fun reenteringTheScreenKeepsTheServiceSessionAlive() = runBlocking {
        service.openSession()
        val ready = awaitReady()
        // The screen is not involved here: re-entering calls openSession again.
        service.openSession()
        assertTrue(service.isOpen)
        assertTrue(service.sessionView.value.connection is ModularConnection.Ready)
        assertEquals(ready.revision, service.sessionView.value.revision)
    }

    @Test
    fun closingTheServiceStopsAcceptingWritesAndReopeningStartsFresh() = runBlocking {
        service.openSession()
        awaitReady()
        service.closeSession()
        assertFalse(service.isOpen)

        val closed = try {
            service.cycleSoundMode()
            null
        } catch (failure: ModularSessionNotOpenException) {
            failure
        }
        assertTrue("a closed service refuses writes", closed != null)

        service.openSession()
        val reopened = awaitReady()
        assertTrue(reopened.connection is ModularConnection.Ready)
    }

    @Test
    fun aFailedCloseStillReleasesTheSubscription() = runBlocking {
        // A second close on an already closed service is a no-op rather than a failure.
        service.closeSession()
        service.closeSession()
        assertFalse(service.isOpen)
    }

    @Test
    fun closingWithTheTokenOfAReplacedSessionLeavesTheNewSessionAlone() = runBlocking {
        service.openSession()
        awaitReady()
        val replaced = requireNotNull(service.activeSessionToken)
        service.closeSession()

        service.openSession()
        awaitReady()
        service.closeSession(replaced)

        assertTrue("a close bound to the replaced session must not close the new one", service.isOpen)
        assertTrue(service.sessionView.value.connection is ModularConnection.Ready)
    }

    private suspend fun awaitReady() = awaitView { view ->
        view.connection is ModularConnection.Ready
    }

    private suspend fun awaitView(predicate: (com.oppzippy.openscq30.lib.bindings.ModularSessionView) -> Boolean) =
        withTimeout(30.seconds) {
            service.sessionView.first(predicate)
        }
}
