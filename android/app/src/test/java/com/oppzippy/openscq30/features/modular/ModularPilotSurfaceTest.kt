package com.oppzippy.openscq30.features.modular

import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import com.oppzippy.openscq30.lib.bindings.ModularConnection
import com.oppzippy.openscq30.lib.bindings.ModularSessionView
import com.oppzippy.openscq30.lib.bindings.ModularSoundMode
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
 * Tests of the one shared surface projection: Compose, the notification, the widget and the LDAC tile
 * render the same revision, a late revision of a replaced session never reaches a surface, and no surface
 * representation can reveal a masked identifier.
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
        val view = view(generation = 1uL, revision = 4uL, mode = ModularSoundMode.NORMAL, ldac = true)
        val surface = view.toSurface()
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
            ),
            widgetState,
        )

        ModularPilotTile.update(surface)
        assertEquals(ModularLdacTileState(enabled = true, writable = true, reason = null), ModularPilotTile.state.value)
    }

    @Test
    fun aReadOnlyLdacFlagKeepsTheTileValueAndItsReason() {
        val view = view(
            generation = 1uL,
            revision = 2uL,
            ldacAvailability = com.oppzippy.openscq30.lib.bindings.ModularAvailability.ReadOnly(
                com.oppzippy.openscq30.lib.bindings.ModularAvailabilityReason.BOTH_EARBUDS_REQUIRED,
            ),
        )
        ModularPilotTile.update(view.toSurface())
        assertEquals(
            ModularLdacTileState(
                enabled = false,
                writable = false,
                reason = ModularPilotAvailabilityReason.BOTH_EARBUDS_REQUIRED,
            ),
            ModularPilotTile.state.value,
        )
        ModularPilotTile.update(ModularPilotSurface.Inactive)
        assertNull(ModularPilotTile.state.value)
    }

    @Test
    fun theProjectionNeverCarriesADeviceIdentifier() {
        val surface = view(generation = 1uL, revision = 1uL).toSurface()
        val representation = surface.toString() + Json.encodeToString<SettingWidgetState>(surface.toWidgetState())
        assertFalse(
            "a surface representation must not contain a Bluetooth address: $representation",
            MAC_ADDRESS.matches(representation),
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
            Regex("([0-9A-Fa-f]{2}:){5}[0-9A-Fa-f]{2}").containsMatchIn(json) || json.contains("DEMO"),
        )
    }

    @Test
    fun aLateRevisionOfAReplacedSessionNeverReachesASurface() = runBlocking {
        val sink = RecordingSurfaceSink()
        val presenter = ModularPilotSurfacePresenter(coordinator, sink, scope)

        presenter.present(view(generation = 2uL, revision = 1uL, mode = ModularSoundMode.NORMAL))
        // A delayed event of the replaced first session arrives after the new session's state.
        presenter.present(view(generation = 1uL, revision = 9uL, mode = ModularSoundMode.TRANSPARENCY))

        assertEquals(1, sink.surfaces.size)
        assertEquals(ModularPilotMode.NORMAL, (sink.surfaces.single() as ModularPilotSurface.Ready).mode)
    }

    @Test
    fun thePresenterIgnoresEveryRevisionWhenNoSurfaceWasPublished() = runBlocking {
        val sink = RecordingSurfaceSink()
        val presenter = ModularPilotSurfacePresenter(coordinator, sink, scope)
        presenter.present(view(generation = 0uL, revision = 1uL))
        assertEquals(1, sink.surfaces.size)
    }

    private fun view(
        generation: ULong,
        revision: ULong,
        mode: ModularSoundMode = ModularSoundMode.NOISE_CANCELING,
        ldac: Boolean = false,
        equalizerAvailability: com.oppzippy.openscq30.lib.bindings.ModularAvailability =
            com.oppzippy.openscq30.lib.bindings.ModularAvailability.Available,
        ldacAvailability: com.oppzippy.openscq30.lib.bindings.ModularAvailability =
            com.oppzippy.openscq30.lib.bindings.ModularAvailability.Available,
    ): ModularPilotView = ModularSessionView(
        revision = revision,
        generation = generation,
        connection = ModularConnection.Ready(
            snapshot(
                mode = mode,
                position = if (mode == ModularSoundMode.NORMAL) 6 else 11,
                ldac = ldac,
                equalizerAvailability = equalizerAvailability,
                ldacAvailability = ldacAvailability,
            ),
        ),
    ).toPilotView()

    private companion object {
        val MAC_ADDRESS = Regex("([0-9A-Fa-f]{2}:){5}[0-9A-Fa-f]{2}")
    }
}
