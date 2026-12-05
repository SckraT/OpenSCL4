package com.oppzippy.openscq30.features.modular

import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import com.oppzippy.openscq30.lib.bindings.ModularAvailability
import com.oppzippy.openscq30.lib.bindings.ModularAvailabilityReason
import com.oppzippy.openscq30.lib.bindings.ModularConnection
import com.oppzippy.openscq30.lib.bindings.ModularSessionView
import com.oppzippy.openscq30.lib.bindings.ModularSoundMode
import com.oppzippy.openscq30.widget.MODULAR_CONNECTION_LOST
import com.oppzippy.openscq30.widget.MODULAR_CONNECTION_READY
import com.oppzippy.openscq30.widget.MODULAR_CONNECTION_RECONNECTING
import com.oppzippy.openscq30.widget.SettingWidgetState
import com.oppzippy.openscq30.widget.toWidgetState
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Tests of the one shared surface projection: the notification, the widget and the LDAC tile render the
 * same revision, a delayed revision of a replaced session never reaches a surface, a failing sink does not
 * freeze the surfaces, and no surface representation can reveal a masked identifier.
 */
class ModularPilotSurfaceTest {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val service = ModularDeviceService(Dispatchers.IO) { FakeModularSessionBridge() }
    private val coordinator = AutoConnectCoordinator(
        session = service,
        isAutoConnectEnabled = { true },
        scope = scope,
    )

    @After
    fun close() {
        scope.cancel()
    }

    @Test
    fun aReadyRevisionMapsTheSameValuesForEverySurface() {
        val surface = view(revision = 4L, mode = ModularSoundMode.NORMAL, ldac = true).toSurface()
        val ready = surface as ModularPilotSurface.Ready
        assertEquals("A3954", ready.deviceLabel)
        assertEquals("04.29", ready.firmware)
        assertEquals(ModularPilotMode.NORMAL, ready.mode)
        assertEquals(10, ready.equalizerGains?.size)
        assertEquals(true, ready.ldac)
        assertTrue(ready.writable)

        val widgetState = surface.toWidgetState()
        assertEquals(
            SettingWidgetState.Modular(
                deviceName = "A3954",
                firmware = "04.29",
                mode = ModularPilotMode.NORMAL.name,
                equalizerGains = List(10) { 0 },
                ldac = true,
                connection = MODULAR_CONNECTION_READY,
            ),
            widgetState,
        )

        ModularPilotTile.update(surface)
        assertEquals(ModularLdacTileState(enabled = true, writable = true, reason = null), ModularPilotTile.state.value)
    }

    @Test
    fun reconnectingKeepsTheLastConfirmedValuesForTheWidget() {
        val failed = ModularSessionView(
            revision = 5uL,
            generation = 2uL,
            connection = ModularConnection.Reconnecting(
                lastConfirmed = snapshot(mode = ModularSoundMode.NORMAL, ldac = true),
                failure = DISCONNECTED_FAILURE,
            ),
        ).toPilotView()
        val surface = ModularPilotState(sequence = 2L, view = failed).view.toSurface()
        val reconnecting = surface as ModularPilotSurface.Reconnecting
        assertEquals("A3954", reconnecting.deviceLabel)
        assertEquals(ModularPilotMode.NORMAL, reconnecting.mode)
        assertEquals(true, reconnecting.ldac)

        val widgetState = surface.toWidgetState() as SettingWidgetState.Modular
        assertEquals(MODULAR_CONNECTION_RECONNECTING, widgetState.connection)
        assertEquals("A3954", widgetState.deviceName)
        assertEquals(ModularPilotMode.NORMAL.name, widgetState.mode)
        assertEquals(true, widgetState.ldac)
    }

    @Test
    fun aLostRevisionOffersTheModularRetryActionAndNoIdentifier() {
        val failed = ModularSessionView(
            revision = 6uL,
            generation = 2uL,
            connection = ModularConnection.Failed(
                failure = DISCONNECTED_FAILURE,
                lastConfirmed = snapshot(),
            ),
        ).toPilotView()
        val surface = ModularPilotState(sequence = 3L, view = failed).view.toSurface()
        val lost = surface as ModularPilotSurface.Lost
        assertEquals("A3954", lost.deviceLabel)
        assertEquals(
            ModularPilotFailure.Transport(
                stage = ModularPilotIoStage.RECEIVE,
                failure = ModularPilotTransportFailure.DISCONNECTED,
            ),
            lost.failure,
        )

        val widgetState = surface.toWidgetState() as SettingWidgetState.Modular
        assertEquals(MODULAR_CONNECTION_LOST, widgetState.connection)
        val json = Json.encodeToString<SettingWidgetState>(widgetState)
        assertFalse(
            "a lost widget state must not carry an identifier: $json",
            MAC_ADDRESS.containsMatchIn(json) || json.contains("DEMO"),
        )
    }

    @Test
    fun aReadOnlyLdacFlagKeepsTheTileValueAndItsReason() {
        val surface = view(
            revision = 2L,
            ldacAvailability = ModularAvailability.ReadOnly(ModularAvailabilityReason.WRITE_NOT_ADMITTED),
        ).toSurface()
        ModularPilotTile.update(surface)
        assertEquals(
            ModularLdacTileState(
                enabled = false,
                writable = false,
                reason = ModularPilotAvailabilityReason.WRITE_NOT_ADMITTED,
            ),
            ModularPilotTile.state.value,
        )
        ModularPilotTile.update(ModularPilotSurface.Inactive)
        assertNull(ModularPilotTile.state.value)
    }

    @Test
    fun theProjectionNeverCarriesADeviceIdentifier() {
        val surface = view(revision = 1L).toSurface()
        val widgetState = surface.toWidgetState()
        val representation = listOf(
            surface.toString(),
            widgetState.toString(),
            Json.encodeToString<SettingWidgetState>(widgetState),
        ).joinToString("\n")
        assertFalse(
            "a surface representation must not contain a Bluetooth address: $representation",
            MAC_ADDRESS.containsMatchIn(representation),
        )
        assertFalse(
            "a surface representation must not contain a serial number: $representation",
            representation.contains("DEMO0000000"),
        )
        assertEquals("A3954", (surface as ModularPilotSurface.Ready).deviceLabel)
    }

    @Test
    fun anUnknownModelFallsBackWithoutAnIdentifier() {
        val surface = ModularPilotSurface.Ready(
            deviceLabel = null,
            firmware = null,
            mode = null,
            equalizerGains = null,
            ldac = null,
            ldacAvailability = null,
            writable = false,
        )
        val state = surface.toWidgetState() as SettingWidgetState.Modular
        assertNull("the widget fallback name is localized, the state carries no identifier", state.deviceName)
        val json = Json.encodeToString<SettingWidgetState>(state)
        assertFalse(
            "a fallback surface state must not carry an identifier: $json",
            MAC_ADDRESS.containsMatchIn(json) || json.contains("DEMO"),
        )
    }

    @Test
    fun aDelayedRevisionWithAnOlderSequenceNeverReachesASurface() = runBlocking {
        val sink = RecordingSurfaceSink()
        val presenter = ModularPilotSurfacePresenter(coordinator, sink, scope)

        presenter.present(state(sequence = 5L, mode = ModularSoundMode.NORMAL))
        // A delayed revision of an older publication arrives after the newer one.
        presenter.present(state(sequence = 4L, mode = ModularSoundMode.TRANSPARENCY))

        assertEquals(1, sink.surfaces.size)
        assertEquals(ModularPilotMode.NORMAL, (sink.surfaces.single() as ModularPilotSurface.Ready).mode)
    }

    @Test
    fun aReplacedSessionThatRestartsItsGenerationIsStillAccepted() = runBlocking {
        val sink = RecordingSurfaceSink()
        val presenter = ModularPilotSurfacePresenter(coordinator, sink, scope)

        // The first session ends at generation 2; the new SessionRunner starts from generation 1 again but
        // the coordinator's surface sequence keeps increasing.
        presenter.present(state(sequence = 8L, view = view(revision = 1L, generation = 2L)))
        presenter.present(
            state(
                sequence = 9L,
                view = view(revision = 1L, generation = 1L, model = "A3062"),
            ),
        )

        assertEquals(2, sink.surfaces.size)
        assertEquals("A3062", (sink.surfaces.last() as ModularPilotSurface.Ready).deviceLabel)
    }

    @Test
    fun aFailingSinkDoesNotFreezeTheSurfaces() = runBlocking {
        var failNext = true
        val delivered = mutableListOf<ModularPilotSurface>()
        val sink = object : ModularPilotSurfaceSink {
            override suspend fun present(surface: ModularPilotSurface) {
                if (failNext) {
                    failNext = false
                    error("the system surface is temporarily unavailable")
                }
                delivered += surface
            }
        }
        val presenter = ModularPilotSurfacePresenter(coordinator, sink, scope) { _, _ -> }

        presenter.present(state(sequence = 1L, mode = ModularSoundMode.NORMAL))
        presenter.present(state(sequence = 2L, mode = ModularSoundMode.NOISE_CANCELING))

        assertEquals(1, delivered.size)
        assertEquals(
            ModularPilotMode.NOISE_CANCELING,
            (delivered.single() as ModularPilotSurface.Ready).mode,
        )
    }

    @Test
    fun theLegacyServiceSuppressesTheModularSurfacesAndReleasesThemAgain() = runBlocking {
        val sink = RecordingSurfaceSink()
        val presenter = ModularPilotSurfacePresenter(coordinator, sink, scope)
        val current = state(sequence = 3L, mode = ModularSoundMode.NORMAL)

        presenter.present(current, legacyActive = true)
        assertEquals(ModularPilotSurface.Suppressed, sink.surfaces.single())

        // The same revision is presented again once the legacy service stops; the sequence alone does not
        // hide the transition.
        presenter.present(current, legacyActive = false)
        assertEquals(2, sink.surfaces.size)
        assertTrue(sink.surfaces.last() is ModularPilotSurface.Ready)
    }

    @Test
    fun theTypedFailureJournalCarriesNoDeviceIdentifier() {
        val failure = ModularPilotFailure.Transport(
            stage = ModularPilotIoStage.RECEIVE,
            failure = ModularPilotTransportFailure.DISCONNECTED,
        )
        val representation = listOf(
            failure.toString(),
            view(revision = 1L).toString(),
            ModularPilotState(sequence = 1L, view = view(revision = 1L)).toString(),
        ).joinToString("\n")
        assertFalse(
            "the copyable typed failure must not contain a Bluetooth address: $representation",
            MAC_ADDRESS.containsMatchIn(representation),
        )
        assertFalse(
            "the copyable typed failure must not contain a serial number: $representation",
            representation.contains("DEMO0000000"),
        )
    }

    private fun state(sequence: Long, view: ModularPilotView): ModularPilotState = ModularPilotState(sequence, view)

    private fun state(sequence: Long, mode: ModularSoundMode = ModularSoundMode.NOISE_CANCELING): ModularPilotState =
        ModularPilotState(sequence, view(revision = sequence, mode = mode))

    private fun view(
        revision: Long,
        generation: Long = 1L,
        mode: ModularSoundMode = ModularSoundMode.NOISE_CANCELING,
        ldac: Boolean = false,
        ldacAvailability: ModularAvailability = ModularAvailability.Available,
        model: String = "A3954",
    ): ModularPilotView = ModularSessionView(
        revision = revision.toULong(),
        generation = generation.toULong(),
        connection = ModularConnection.Ready(
            snapshot(
                mode = mode,
                position = if (mode == ModularSoundMode.NORMAL) 6 else 11,
                ldac = ldac,
                ldacAvailability = ldacAvailability,
                model = model,
                capabilities = if (model == "A3954") defaultCapabilities() else unpositionedCapabilities(),
                modeOptions = if (model == "A3954") defaultModeOptions() else emptyList(),
            ),
        ),
    ).toPilotView()

    private companion object {
        val MAC_ADDRESS = Regex("([0-9A-Fa-f]{2}:){5}[0-9A-Fa-f]{2}")
    }
}
