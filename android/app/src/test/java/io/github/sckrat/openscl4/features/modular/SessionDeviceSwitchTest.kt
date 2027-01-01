package io.github.sckrat.openscl4.features.modular

import io.github.sckrat.openscl4.features.autoconnect.AutoConnectCoordinator
import io.github.sckrat.openscl4.widget.MODULAR_CONNECTION_READY
import io.github.sckrat.openscl4.widget.SettingWidgetState
import io.github.sckrat.openscl4.widget.toWidgetState
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The surfaces follow a device switch between two different models.
 *
 * The fake bridge opens a different public model per session, so the surfaces have to replace every value of
 * the previous device, and a delayed revision of the replaced session must not overwrite the new one. The
 * model name is the only device identity a surface may show; the test also asserts that no address or serial
 * number appears in the widget representation.
 */
class SessionDeviceSwitchTest {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val sessions = FakeModularSessions(
        models = listOf("A3954", "A3062"),
        generations = listOf(2L, 1L),
    )
    private val service = ModularDeviceService(Dispatchers.IO) { sessions() }
    private val coordinator = AutoConnectCoordinator(
        session = service,
        isAutoConnectEnabled = { true },
        scope = scope,
    )
    private val sink = RecordingSurfaceSink()
    private val presenter = testPresenter(coordinator, scope, sink).also { it.ensureStarted() }

    @After
    fun close() = runBlocking {
        coordinator.disconnectSession()
        service.closeSession()
        scope.cancel()
    }

    @Test
    fun switchingTheDeviceReplacesEverySurfaceValue() = runBlocking {
        openSession(expectedSessions = 1)
        val first = awaitReady("A3954")
        assertEquals("A3954", first.deviceLabel)
        val firstPublish = coordinator.sessionState.value
        // The fake first session reports a later connection generation; the replacement starts from one
        // again, exactly like a new SessionRunner.
        assertEquals(2L, firstPublish.view.generation)
        assertEquals(
            SettingWidgetState.Modular(
                publicationProcess = DeviceActionProcess.id,
                deviceName = "A3954",
                firmware = "04.29",
                mode = SessionMode.NOISE_CANCELING.name,
                equalizerGains = first.equalizerGains,
                ldac = false,
                connection = MODULAR_CONNECTION_READY,
                sequence = firstPublish.sequence,
            ),
            first.toWidgetState(revision = DeviceSurfaceRevision(firstPublish.sequence, null)),
        )

        coordinator.disconnectSession()
        awaitSurface { it is DeviceSurface.Inactive }

        openSession(expectedSessions = 2)
        val second = awaitReady("A3062")
        assertEquals("A3062", second.deviceLabel)
        assertEquals(SessionMode.NOISE_CANCELING, second.mode)
        val switchedPublish = coordinator.sessionState.value
        // The replacement restarts the connection generation from one; the surface sequence keeps growing,
        // so the surface can still order the new session after the old one.
        assertEquals(1L, switchedPublish.view.generation)
        assertTrue(switchedPublish.sequence > firstPublish.sequence)
        val switched = second.toWidgetState(
            revision = DeviceSurfaceRevision(switchedPublish.sequence, null),
        ) as SettingWidgetState.Modular
        assertEquals("A3062", switched.deviceName)
        assertEquals(switchedPublish.sequence, switched.sequence)
        assertNull("the previous firmware does not survive the switch", switched.firmware)

        // A delayed revision of the replaced A3954 session must not overwrite the A3062 surface.
        val previous = sessions.created.first()
        previous.deliverToListener(
            SessionViewBuilder.ready(
                model = "A3954",
                revision = previous.current.revision + 1uL,
            ),
        )
        withTimeout(10.seconds) {
            while (sink.surfaces.last() !is DeviceSurface.Ready ||
                (sink.surfaces.last() as DeviceSurface.Ready).deviceLabel != "A3062"
            ) {
                delay(5)
            }
        }
        assertEquals("A3062", (sink.surfaces.last() as DeviceSurface.Ready).deviceLabel)
    }

    /** Requests a session and publishes the fake bridge's confirmed state once it subscribed. */
    private fun openSession(expectedSessions: Int) {
        coordinator.requestSessionOpen()
        sessions.awaitNewSubscription(expectedSessions, timeoutMillis = 30_000).emitReady()
    }

    private suspend fun awaitReady(model: String): DeviceSurface.Ready = withTimeout(30.seconds) {
        while (true) {
            val ready = sink.surfaces.lastOrNull() as? DeviceSurface.Ready
            if (ready?.deviceLabel == model) {
                return@withTimeout ready
            }
            delay(10)
        }
        error("unreachable")
    }

    private suspend fun awaitSurface(predicate: (DeviceSurface) -> Boolean) = withTimeout(30.seconds) {
        while (true) {
            if (sink.surfaces.lastOrNull()?.let(predicate) == true) {
                return@withTimeout
            }
            delay(10)
        }
    }
}

/** Builds a binding view for the fake bridge delivery a test needs. */
private object SessionViewBuilder {
    fun ready(model: String, revision: ULong) = readyView(revision = revision, model = model)
}
