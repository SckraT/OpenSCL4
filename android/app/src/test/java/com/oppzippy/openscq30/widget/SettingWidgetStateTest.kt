package com.oppzippy.openscq30.widget

import androidx.datastore.preferences.core.mutablePreferencesOf
import com.oppzippy.openscq30.features.soundcoredevice.service.ConnectionStatus
import com.oppzippy.openscq30.features.soundcoredevice.service.DeviceConnectionManager
import com.oppzippy.openscq30.lib.bindings.SessionFailureReason
import com.oppzippy.openscq30.lib.wrapper.PairedDevice
import com.oppzippy.openscq30.widget.MODULAR_CONNECTION_LOST
import com.oppzippy.openscq30.widget.MODULAR_CONNECTION_READY
import com.oppzippy.openscq30.widget.staleModularReset
import io.mockk.mockk
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class SettingWidgetStateTest {
    private val manager = mockk<DeviceConnectionManager>(relaxed = true)

    @Test
    fun retryRendersAnAlreadyPersistedReadyWidget() = runTest {
        val ready = SettingWidgetState.Modular(deviceName = "A3954", connection = MODULAR_CONNECTION_READY)
        assertWidgetRenderRetried(initial = null, expected = ready) { ready }
    }

    @Test
    fun retryRendersAnAlreadyPersistedWidgetReset() = runTest {
        val ready = SettingWidgetState.Modular(deviceName = "A3954", connection = MODULAR_CONNECTION_READY)
        assertWidgetRenderRetried(
            initial = ready,
            expected = SettingWidgetState.Disconnected(emptyList()),
            replacement = ::staleModularReset,
        )
    }

    private suspend fun assertWidgetRenderRetried(
        initial: SettingWidgetState?,
        expected: SettingWidgetState,
        replacement: (SettingWidgetState?) -> SettingWidgetState?,
    ) {
        val preferences = mutablePreferencesOf()
        val failure = IllegalStateException("the launcher update failed")
        var rendered: SettingWidgetState? = initial
        var attempts = 0

        initial?.let { preferences[SettingWidget.STATE_KEY] = Json.encodeToString<SettingWidgetState>(it) }
        suspend fun publish() = publishModularWidgetState(
            edit = { change -> change(preferences) },
            render = {
                if (attempts++ == 0) throw failure
                val json = requireNotNull(preferences[SettingWidget.STATE_KEY])
                rendered = Json.decodeFromString<SettingWidgetState>(json)
            },
            replacement = { json ->
                val current = json?.let { Json.decodeFromString<SettingWidgetState>(it) }
                replacement(current)?.let { Json.encodeToString<SettingWidgetState>(it) }
            },
        )

        assertSame(failure, runCatching { publish() }.exceptionOrNull())
        assertEquals(initial, rendered)
        assertEquals(
            expected,
            Json.decodeFromString<SettingWidgetState>(requireNotNull(preferences[SettingWidget.STATE_KEY])),
        )
        assertTrue(publish())
        assertEquals(expected, rendered)

        assertTrue(publish())
        assertEquals(2, attempts)
    }

    @Test
    fun recoveringMapsToTheRecoveringWidgetState() {
        assertEquals(
            SettingWidgetState.Recovering("Liberty 4 Pro"),
            recoveryWidgetState(
                ConnectionStatus.Recovering(
                    manager,
                    "AA:BB",
                    attempt = 1,
                    reason = SessionFailureReason.TRANSPORT_LOST,
                ),
                "Liberty 4 Pro",
            ),
        )
    }

    @Test
    fun lostMapsToTheLostWidgetStateWithItsMacAddress() {
        assertEquals(
            SettingWidgetState.Lost("Liberty 4 Pro", "AA:BB"),
            recoveryWidgetState(
                ConnectionStatus.Lost(manager, "AA:BB", reason = SessionFailureReason.CONNECT_TIMED_OUT),
                "Liberty 4 Pro",
            ),
        )
    }

    @Test
    fun connectedIsNotAWidgetRecoveryState() {
        assertNull(recoveryWidgetState(ConnectionStatus.Connected(manager, "AA:BB"), "Liberty 4 Pro"))
    }

    @Test
    fun recoveryStatesSurviveWidgetStateSerialization() {
        listOf(
            SettingWidgetState.Recovering("Liberty 4 Pro"),
            SettingWidgetState.Lost("Liberty 4 Pro", "AA:BB"),
        ).forEach { state ->
            assertEquals(state, Json.decodeFromString<SettingWidgetState>(Json.encodeToString(state)))
        }
    }

    @Test
    fun modularStateSurvivesWidgetStateSerialization() {
        val state: SettingWidgetState = SettingWidgetState.Modular(
            deviceName = "A3954",
            firmware = "04.29",
            mode = "NORMAL",
            equalizerGains = listOf(0, 10, -10, 0, 0, 0, 0, 0, 0, 0),
            ldac = true,
        )
        assertEquals(state, Json.decodeFromString<SettingWidgetState>(Json.encodeToString(state)))
    }

    @Test
    fun aModularStateWithoutADeviceNameCarriesNoIdentifier() {
        val modular = SettingWidgetState.Modular(deviceName = null, mode = "NOISE_CANCELING", ldac = false)
        val state: SettingWidgetState = modular
        val json = Json.encodeToString<SettingWidgetState>(state)
        assertNull("the widget renders its localized fallback name", modular.deviceName)
        assertEquals(state, Json.decodeFromString<SettingWidgetState>(json))
        assertFalse(
            "the cached modular widget state must not carry an identifier: $json",
            Regex("([0-9A-Fa-f]{2}:){5}[0-9A-Fa-f]{2}").containsMatchIn(json) || json.contains("DEMO"),
        )
    }

    @Test
    fun modularWidgetStateKeepsTheSurfaceRevisionAndTheTypedFailureCode() {
        val modular = SettingWidgetState.Modular(
            deviceName = "A3954",
            connection = MODULAR_CONNECTION_LOST,
            sequence = 42L,
            failureCode = "TRANSPORT_DISCONNECTED",
        )
        val state: SettingWidgetState = modular
        val decoded = Json.decodeFromString<SettingWidgetState>(Json.encodeToString(state))
        assertEquals(state, decoded)
        val json = Json.encodeToString<SettingWidgetState>(state)
        assertFalse("the widget state must not carry an identifier: $json", json.contains("AA:BB"))
        assertFalse(json.contains("DEMO"))
    }

    @Test
    fun aStaleModularWidgetStateIsResetButALegacyStateKeepsItsPairedDevices() {
        val modular: SettingWidgetState = SettingWidgetState.Modular(
            deviceName = "A3954",
            connection = MODULAR_CONNECTION_READY,
            sequence = 7L,
        )
        assertEquals(SettingWidgetState.Disconnected(emptyList()), staleModularReset(modular))

        val legacy: SettingWidgetState = SettingWidgetState.Disconnected(
            pairedDevices = listOf(
                PairedDevice(macAddress = "AA:BB:CC:DD:EE:FF", model = "SoundcoreA3954", isDemo = false),
            ),
        )
        assertNull(
            "the legacy widget must keep its paired-device list across a restart",
            staleModularReset(legacy),
        )
        assertNull(staleModularReset(SettingWidgetState.Connected(deviceName = "Liberty 4 Pro")))
        assertNull(staleModularReset(null))
    }
}
