package com.oppzippy.openscq30.ui.deviceselection

import com.oppzippy.openscq30.R
import com.oppzippy.openscq30.features.modular.ModularPilotAvailability
import com.oppzippy.openscq30.features.modular.ModularPilotBattery
import com.oppzippy.openscq30.features.modular.ModularPilotCatalogEntry
import com.oppzippy.openscq30.features.modular.ModularPilotConnection
import com.oppzippy.openscq30.features.modular.ModularPilotFailure
import com.oppzippy.openscq30.features.modular.ModularPilotIoStage
import com.oppzippy.openscq30.features.modular.ModularPilotReadOnlyReason
import com.oppzippy.openscq30.features.modular.ModularPilotSettingKind
import com.oppzippy.openscq30.features.modular.ModularPilotSnapshot
import com.oppzippy.openscq30.features.modular.ModularPilotState
import com.oppzippy.openscq30.features.modular.ModularPilotTransportFailure
import com.oppzippy.openscq30.features.modular.ModularPilotView
import com.oppzippy.openscq30.features.modular.summaryRes
import com.oppzippy.openscq30.lib.wrapper.PairedDevice
import com.oppzippy.openscq30.lib.wrapper.Setting
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ActiveDeviceTest {
    private val liberty = PairedDevice("F4:9D:8A:7C:99:06", "SoundcoreA3954", false)
    private val q30 = PairedDevice("AC:12:2F:C8:6E:08", "SoundcoreA3028", false)
    private val devices = listOf(q30, liberty)

    @Test
    fun connectedDeviceIsFeaturedEvenIfAnotherWasUsedLast() {
        assertEquals(liberty, featuredDevice(devices, "f4:9d:8a:7c:99:06", q30.macAddress))
    }

    @Test
    fun lastUsedDeviceIsFeaturedWhenNothingIsConnected() {
        assertEquals(liberty, featuredDevice(devices, null, liberty.macAddress))
    }

    @Test
    fun firstDeviceIsFeaturedWithoutHistory() {
        assertEquals(q30, featuredDevice(devices, null, null))
        assertEquals(q30, featuredDevice(devices, null, "00:00:00:00:00:00"))
    }

    @Test
    fun nothingIsFeaturedWithoutDevices() {
        assertNull(featuredDevice(emptyList(), liberty.macAddress, liberty.macAddress))
    }

    @Test
    fun brandIsSplitFromTheModelName() {
        assertEquals("Soundcore" to "Liberty 4 Pro", splitBrand("Soundcore Liberty 4 Pro"))
        assertEquals(null to "Development Device", splitBrand("Development Device"))
        assertEquals(null to "Soundcore", splitBrand("Soundcore"))
    }

    @Test
    fun theMissingEarbudIsShownAsADash() {
        val right = DeviceBattery(R.string.sound_overview_right, "66%", 0.66f)
        val case = DeviceBattery(R.string.sound_overview_case, "80%", 0.8f)
        assertEquals(
            listOf(DeviceBattery(R.string.sound_overview_left, "—", null), right, case),
            withMissingEarbud(listOf(right, case), oneEarbudOnly = true),
        )
    }

    @Test
    fun batteriesStayAsTheyAreWithBothEarbudsOrNone() {
        val left = DeviceBattery(R.string.sound_overview_left, "77%", 0.77f)
        val right = DeviceBattery(R.string.sound_overview_right, "66%", 0.66f)
        val headphones = DeviceBattery(R.string.sound_overview_battery, "50%", 0.5f)
        assertEquals(listOf(right), withMissingEarbud(listOf(right), oneEarbudOnly = false))
        assertEquals(listOf(left, right), withMissingEarbud(listOf(left, right), oneEarbudOnly = true))
        assertEquals(listOf(headphones), withMissingEarbud(listOf(headphones), oneEarbudOnly = true))
    }

    @Test
    fun batteriesAreReadInOverviewOrder() {
        val settings = mapOf(
            "caseBatteryLevel" to Setting.InformationSetting("8/10", "80%"),
            "batteryLevelLeft" to Setting.InformationSetting("77/100", "77%"),
            "batteryLevelRight" to Setting.InformationSetting("66/100", "66%"),
        )
        assertEquals(
            listOf(
                DeviceBattery(R.string.sound_overview_left, "77%", 0.77f),
                DeviceBattery(R.string.sound_overview_right, "66%", 0.66f),
                DeviceBattery(R.string.sound_overview_case, "80%", 0.8f),
            ),
            deviceBatteries(settings),
        )
    }

    @Test
    fun aReadyModularSessionProjectsToAControlledActiveDeviceWithItsBatteries() {
        val state = modularState(
            ModularPilotConnection.Ready(
                snapshot(
                    catalog = listOf(
                        catalogBattery("batteryLevelLeft", "77/100", "77%"),
                        catalogBattery("batteryLevelRight", "66/100", "66%"),
                        catalogBattery("caseBatteryLevel", "8/10", "80%"),
                    ),
                ),
            ),
        )

        assertEquals(
            ActiveDevice(
                liberty.macAddress,
                ActiveDeviceState.Connected,
                listOf(
                    DeviceBattery(R.string.sound_overview_left, "77%", 0.77f),
                    DeviceBattery(R.string.sound_overview_right, "66%", 0.66f),
                    DeviceBattery(R.string.sound_overview_case, "80%", 0.8f),
                ),
            ),
            modularListActiveDevice(liberty.macAddress, state, showOneEarbudBadge = true),
        )
    }

    @Test
    fun aConnectingOrReconnectingModularSessionIsConnectingAndASettledLossIsHidden() {
        assertEquals(
            ActiveDevice(liberty.macAddress, ActiveDeviceState.Connecting),
            modularListActiveDevice(
                liberty.macAddress,
                modularState(ModularPilotConnection.Connecting),
                showOneEarbudBadge = true,
            ),
        )
        val failure = ModularPilotFailure.Transport(
            stage = ModularPilotIoStage.RECEIVE,
            failure = ModularPilotTransportFailure.DISCONNECTED,
        )
        assertEquals(
            ActiveDevice(liberty.macAddress, ActiveDeviceState.Connecting),
            modularListActiveDevice(
                liberty.macAddress,
                modularState(ModularPilotConnection.Reconnecting(snapshot(), failure)),
                showOneEarbudBadge = true,
            ),
        )
        assertEquals(
            ActiveDevice(
                liberty.macAddress,
                ActiveDeviceState.Failed,
                failureSummaryRes = failure.summaryRes(),
            ),
            modularListActiveDevice(
                liberty.macAddress,
                modularState(ModularPilotConnection.Failed(failure, lastConfirmed = snapshot())),
                showOneEarbudBadge = true,
            ),
        )
        assertNull(
            modularListActiveDevice(
                liberty.macAddress,
                modularState(ModularPilotConnection.PoweredOff),
                showOneEarbudBadge = true,
            ),
        )
        assertNull(
            modularListActiveDevice(
                liberty.macAddress,
                modularState(ModularPilotConnection.Closed),
                showOneEarbudBadge = true,
            ),
        )
    }

    @Test
    fun aReadOnlyModularSessionWithConfirmedStateIsControlledWithItsBatteries() {
        val state = modularState(
            ModularPilotConnection.ReadOnly(
                reason = ModularPilotReadOnlyReason.UNKNOWN_IDENTITY,
                model = "A3954",
                lastConfirmed = snapshot(
                    catalog = listOf(
                        catalogBattery("batteryLevelLeft", "77/100", "77%"),
                        catalogBattery("batteryLevelRight", "66/100", "66%"),
                    ),
                ),
            ),
        )

        assertEquals(
            ActiveDevice(
                liberty.macAddress,
                ActiveDeviceState.ReadOnly,
                listOf(
                    DeviceBattery(R.string.sound_overview_left, "77%", 0.77f),
                    DeviceBattery(R.string.sound_overview_right, "66%", 0.66f),
                ),
                readOnlySummaryRes = ModularPilotReadOnlyReason.UNKNOWN_IDENTITY.summaryRes(),
            ),
            modularListActiveDevice(liberty.macAddress, state, showOneEarbudBadge = true),
        )
    }

    @Test
    fun aReadOnlySessionWithoutConfirmedStateShowsItsCauseAndAPoweringOffSessionIsConnecting() {
        assertEquals(
            ActiveDevice(
                liberty.macAddress,
                ActiveDeviceState.ReadOnly,
                readOnlySummaryRes = ModularPilotReadOnlyReason.UNKNOWN_IDENTITY.summaryRes(),
            ),
            modularListActiveDevice(
                liberty.macAddress,
                modularState(
                    ModularPilotConnection.ReadOnly(
                        reason = ModularPilotReadOnlyReason.UNKNOWN_IDENTITY,
                        model = "A3954",
                        lastConfirmed = null,
                    ),
                ),
                showOneEarbudBadge = true,
            ),
        )
        assertEquals(
            ActiveDevice(liberty.macAddress, ActiveDeviceState.Connecting),
            modularListActiveDevice(
                liberty.macAddress,
                modularState(ModularPilotConnection.PoweringOff),
                showOneEarbudBadge = true,
            ),
        )
    }

    @Test
    fun aDemoSessionWithoutARealAddressHasNoActiveDevice() {
        assertNull(
            modularListActiveDevice(
                address = null,
                state = modularState(ModularPilotConnection.Ready(snapshot())),
                showOneEarbudBadge = true,
            ),
        )
    }

    private fun modularState(connection: ModularPilotConnection) = ModularPilotState(
        sequence = 1,
        view = ModularPilotView(revision = 0, generation = 1, connection = connection),
    )

    private fun snapshot(catalog: List<ModularPilotCatalogEntry> = emptyList()) = ModularPilotSnapshot(
        model = "A3954",
        firmware = null,
        battery = ModularPilotBattery(device = null, left = null, right = null, case = null),
        charging = null,
        mode = null,
        modePosition = null,
        catalog = catalog,
    )

    private fun catalogBattery(settingId: String, raw: String, label: String) = ModularPilotCatalogEntry(
        settingId = settingId,
        category = "battery",
        kind = ModularPilotSettingKind.INFORMATION,
        setting = Setting.InformationSetting(raw, label),
        availability = ModularPilotAvailability.Available,
    )
}
