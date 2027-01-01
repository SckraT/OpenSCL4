package io.github.sckrat.openscl4.ui

import io.github.sckrat.openscl4.R
import io.github.sckrat.openscl4.features.modular.DemoSessionUiState
import io.github.sckrat.openscl4.features.modular.ModularDeviceSettingsContent
import io.github.sckrat.openscl4.features.modular.SessionBattery
import io.github.sckrat.openscl4.features.modular.SessionConnection
import io.github.sckrat.openscl4.features.modular.SessionMode
import io.github.sckrat.openscl4.features.modular.SessionSnapshot
import io.github.sckrat.openscl4.features.modular.SessionView
import io.github.sckrat.openscl4.features.modular.withoutPhoneLinkDependentValues
import io.github.sckrat.openscl4.lib.wrapper.Setting
import io.github.sckrat.openscl4.ui.deviceselection.ActiveDevice
import io.github.sckrat.openscl4.ui.deviceselection.ActiveDeviceState
import io.github.sckrat.openscl4.ui.deviceselection.DeviceBattery
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The phone-link gate keeps the last confirmed snapshot for read-only rows, but no surface may
 * claim a live connection or current battery and firmware while the phone has no Bluetooth link.
 */
class PhoneLinkPresentationTest {
    private val syntheticAddress = "synthetic-device"

    private fun readyConnection(): SessionConnection = SessionConnection.Ready(
        SessionSnapshot(
            model = "SoundcoreA3954",
            firmware = "04.29",
            battery = SessionBattery(device = 83, left = 90, right = 90, case = 100),
            charging = false,
            mode = SessionMode.NORMAL,
            modePosition = 0,
        ),
    )

    @Test
    fun blockedDeviceOverviewDoesNotClaimConnectedOrCurrentBatteryAndFirmware() {
        val presentation = phoneLinkDevicePresentation(phoneLinkBlocked = true, phoneLinkSyncing = false)

        assertNull("a blocked link is not connected", presentation.state)
        assertFalse("battery is not current under the gate", presentation.showBatteries)
        assertFalse("firmware is not current under the gate", presentation.showFirmware)
        assertTrue("the blocked card explains the stale values", presentation.showStaleStateNotice)
    }

    @Test
    fun blockedSyncingDeviceOverviewShowsConnectingWithoutCurrentValues() {
        val presentation = phoneLinkDevicePresentation(phoneLinkBlocked = true, phoneLinkSyncing = true)

        assertEquals(ActiveDeviceState.Connecting, presentation.state)
        assertFalse(presentation.showBatteries)
        assertFalse(presentation.showFirmware)
        assertTrue(presentation.showStaleStateNotice)
    }

    @Test
    fun unblockedDeviceOverviewKeepsConnectedStateWithBatteryAndFirmware() {
        val presentation = phoneLinkDevicePresentation(phoneLinkBlocked = false, phoneLinkSyncing = false)

        assertEquals(ActiveDeviceState.Connected, presentation.state)
        assertTrue(presentation.showBatteries)
        assertTrue(presentation.showFirmware)
        assertFalse(presentation.showStaleStateNotice)
    }

    @Test
    fun blockedSessionStatusIsNotConnected() {
        val ready = readyConnection()
        val blockedStatus = sessionConnectionStatusRes(ready, phoneLinkBlocked = true, phoneLinkSyncing = false)
        val syncingStatus = sessionConnectionStatusRes(ready, phoneLinkBlocked = true, phoneLinkSyncing = true)
        val readyStatus = sessionConnectionStatusRes(ready, phoneLinkBlocked = false, phoneLinkSyncing = false)

        assertEquals(R.string.sound_device_not_connected, blockedStatus)
        assertNotEquals(R.string.session_status_connected, blockedStatus)
        assertNotEquals(R.string.connected, blockedStatus)
        assertEquals(R.string.session_status_reconnecting, syncingStatus)
        assertNotEquals(R.string.session_status_connected, syncingStatus)
        assertEquals("the unblocked status is unchanged", R.string.session_status_connected, readyStatus)
    }

    @Test
    fun blockedSessionSnapshotHidesCurrentFirmwareAndBattery() {
        val blocked = sessionSnapshotPresentation(phoneLinkBlocked = true)
        val unblocked = sessionSnapshotPresentation(phoneLinkBlocked = false)

        assertFalse(blocked.showFirmware)
        assertFalse(blocked.showBatteries)
        assertFalse(blocked.showCharging)
        assertTrue(blocked.showStaleStateNotice)

        assertTrue(unblocked.showFirmware)
        assertTrue(unblocked.showBatteries)
        assertTrue(unblocked.showCharging)
        assertFalse(unblocked.showStaleStateNotice)
    }

    @Test
    fun blockedSessionStateDrivesTheGatedStatusAndSnapshotPresentation() {
        val blocked = DemoSessionUiState(
            view = SessionView(revision = 1, generation = 1, connection = readyConnection()),
            phoneLinkBlocked = true,
        )

        assertEquals(
            R.string.sound_device_not_connected,
            sessionConnectionStatusRes(blocked.view.connection, blocked.phoneLinkBlocked, blocked.phoneLinkSyncing),
        )
        assertFalse(sessionSnapshotPresentation(blocked.phoneLinkBlocked).showBatteries)
        assertFalse(sessionSnapshotPresentation(blocked.phoneLinkBlocked).showFirmware)
    }

    @Test
    fun blockedDeviceListDoesNotKeepTheConnectedActiveDeviceOrItsBattery() {
        val battery = DeviceBattery(label = R.string.sound_overview_battery, value = "83%", progress = 0.83f)
        val previous = ActiveDevice(
            macAddress = syntheticAddress,
            state = ActiveDeviceState.Connected,
            batteries = listOf(battery),
        )

        assertNull(
            phoneLinkGatedActiveDevice(
                syntheticAddress,
                phoneLinkBlocked = true,
                phoneLinkSyncing = false,
                connected = previous,
            ),
        )

        val syncing = phoneLinkGatedActiveDevice(
            syntheticAddress,
            phoneLinkBlocked = true,
            phoneLinkSyncing = true,
            connected = previous,
        )
        assertEquals(ActiveDeviceState.Connecting, syncing?.state)
        assertTrue(syncing?.batteries.orEmpty().isEmpty())

        val connected = phoneLinkGatedActiveDevice(
            syntheticAddress,
            phoneLinkBlocked = false,
            phoneLinkSyncing = false,
            connected = previous,
        )
        assertEquals("unblocked list behaviour is unchanged", ActiveDeviceState.Connected, connected?.state)
        assertEquals(listOf(battery), connected?.batteries)
    }

    @Test
    fun blockedDeviceScreenHidesBatteryAndFirmwareInformationRows() {
        val battery = Setting.InformationSetting("83%", "83%")
        val firmware = Setting.InformationSetting("04.29", "04.29")
        val toggle = Setting.ToggleSetting(true)
        val content = ModularDeviceSettingsContent(
            deviceModel = "SoundcoreA3954",
            firmware = "04.29",
            byCategory = mapOf(
                "deviceInformation" to listOf(
                    "batteryLevel" to battery,
                    "firmwareVersion" to firmware,
                ),
                "miscellaneous" to listOf("wearingDetection" to toggle),
            ),
            settings = listOf(
                "batteryLevel" to battery,
                "firmwareVersion" to firmware,
                "wearingDetection" to toggle,
            ),
            availability = emptyMap(),
            controls = emptyMap(),
            peers = null,
        )

        val gated = content.withoutPhoneLinkDependentValues()

        assertNull("firmware is not current under the gate", gated.firmware)
        assertEquals(listOf("wearingDetection"), gated.settings.map { it.first })
        assertEquals(listOf("wearingDetection"), gated.byCategory.getValue("miscellaneous").map { it.first })
        assertFalse(gated.byCategory.containsKey("deviceInformation"))
        assertEquals("unblocked content keeps its rows", 3, content.settings.size)
        assertEquals("04.29", content.firmware)
    }
}
