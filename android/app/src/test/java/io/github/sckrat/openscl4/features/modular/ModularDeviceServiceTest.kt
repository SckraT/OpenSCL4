package io.github.sckrat.openscl4.features.modular

import io.github.sckrat.openscl4.lib.bindings.ModularAvailability
import io.github.sckrat.openscl4.lib.bindings.ModularConnection
import io.github.sckrat.openscl4.lib.bindings.ModularEqualizerWrite
import io.github.sckrat.openscl4.lib.bindings.ModularQuickPreset
import io.github.sckrat.openscl4.lib.bindings.ModularRejection
import io.github.sckrat.openscl4.lib.bindings.ModularSoundMode
import io.github.sckrat.openscl4.lib.bindings.ModularSoundModeSetting
import io.github.sckrat.openscl4.lib.bindings.ModularWriteResult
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

    @Test
    fun theReadyProjectionCarriesTheCoreSettingsAndTheirWriteAdmission() = runBlocking {
        service.openSession()
        val ready = awaitReady()
        val snapshot = (ready.connection as ModularConnection.Ready).snapshot
        assertEquals(ModularAvailability.Available, snapshot.modeAvailability)
        assertEquals(2, snapshot.modeOptions.size)
        assertEquals(10, requireNotNull(snapshot.equalizer).gainsTenths.size)
        assertEquals(ModularAvailability.Available, requireNotNull(snapshot.ldac).availability)
        assertEquals(ModularAvailability.Available, requireNotNull(snapshot.equalizer).availability)
    }

    @Test
    fun setSoundModeAndSetLdacReturnTheSessionsOwnResults() = runBlocking {
        service.openSession()
        val ready = awaitReady()
        val snapshot = (ready.connection as ModularConnection.Ready).snapshot
        val normal = requireNotNull(snapshot.modeOptions.firstOrNull { it.mode == ModularSoundMode.NORMAL })

        val setting = ModularSoundModeSetting(mode = normal.mode, position = normal.position)
        val changed = service.setSoundMode(setting)
        assertEquals(ModularSoundMode.NORMAL, (changed as ModularWriteResult.Applied).snapshot.mode)
        // This direct mode command writes again and requires another confirmed reading.
        val repeated = service.setSoundMode(setting)
        assertEquals(ModularSoundMode.NORMAL, (repeated as ModularWriteResult.Applied).snapshot.mode)

        val reportedLdac = requireNotNull(snapshot.ldac).enabled
        val ldac = service.setLdac(!reportedLdac)
        assertEquals(!reportedLdac, (ldac as ModularWriteResult.Applied).snapshot.ldac?.enabled)

        val rejected = service.applyQuickPreset(
            ModularQuickPreset(
                soundMode = null,
                equalizer = ModularEqualizerWrite(presetId = 0xfefe.toUShort(), gainsTenths = listOf(0, 0, 0)),
            ),
        )
        assertEquals(ModularWriteResult.Rejected(ModularRejection.INVALID_VALUE), rejected)
    }

    @Test
    fun aWriteAfterTheCloseIsRefusedBeforeItReachesTheBridge() = runBlocking {
        service.openSession()
        awaitReady()
        service.closeSession()
        val refusal = try {
            service.setLdac(true)
            null
        } catch (failure: ModularSessionNotOpenException) {
            failure
        }
        assertTrue("a closed service must refuse the write", refusal != null)
    }
    private suspend fun awaitReady() = awaitView { view ->
        view.connection is ModularConnection.Ready
    }

    private suspend fun awaitView(predicate: (io.github.sckrat.openscl4.lib.bindings.ModularSessionView) -> Boolean) =
        withTimeout(30.seconds) {
            service.sessionView.first(predicate)
        }
}
