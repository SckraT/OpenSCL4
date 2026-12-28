package com.oppzippy.openscq30.ui.deviceselection

import androidx.annotation.StringRes
import com.oppzippy.openscq30.R
import com.oppzippy.openscq30.features.modular.ModularPilotConnection
import com.oppzippy.openscq30.features.modular.ModularPilotState
import com.oppzippy.openscq30.features.modular.snapshot
import com.oppzippy.openscq30.features.modular.summaryRes
import com.oppzippy.openscq30.features.modular.toDeviceSettingsContent
import com.oppzippy.openscq30.lib.bindings.ClientBattery
import com.oppzippy.openscq30.lib.bindings.ClientBatteryLabel
import com.oppzippy.openscq30.lib.bindings.clientDeviceBatteries
import com.oppzippy.openscq30.lib.bindings.clientWithMissingEarbud
import com.oppzippy.openscq30.lib.wrapper.PairedDevice
import com.oppzippy.openscq30.lib.wrapper.Setting
import com.oppzippy.openscq30.ui.sound.isOnlyOneEarbudConnected

enum class ActiveDeviceState {
    Connecting,
    Connected,
    ReadOnly,
    Failed,
}

data class DeviceBattery(@StringRes val label: Int, val value: String, val progress: Float?)

/** The device the app is connecting or connected to, with its battery levels once they are known. */
data class ActiveDevice(
    val macAddress: String,
    val state: ActiveDeviceState,
    val batteries: List<DeviceBattery> = emptyList(),
    /** Only one earbud is connected, and the user wants to be told. */
    val oneEarbudOnly: Boolean = false,
    /** The typed cause a failed session reports to the list; null while the session is healthy. */
    @StringRes val failureSummaryRes: Int? = null,
    @StringRes val readOnlySummaryRes: Int? = null,
)

/** The app-control axis for the device list, derived from the active device screen state. */
fun ActiveDevice?.toAppControlSnapshot(): AppControlSnapshot = if (this == null) {
    AppControlSnapshot()
} else {
    AppControlSnapshot(
        macAddress = macAddress,
        phase = state.toAppControlPhase(),
        failureSummaryRes = failureSummaryRes,
        readOnlySummaryRes = readOnlySummaryRes,
    )
}

internal fun ActiveDeviceState.toAppControlPhase(): AppControl = when (this) {
    ActiveDeviceState.Connecting -> AppControl.Connecting
    ActiveDeviceState.Connected, ActiveDeviceState.ReadOnly, ActiveDeviceState.Failed -> AppControl.Controlling
}

/** The confirmed settings of a modular session: the same list the device screen reads. */
internal fun ModularPilotState.modularListSettings(): Map<String, Setting> =
    snapshot()?.toDeviceSettingsContent()?.settings.orEmpty().toMap()

/**
 * The device list's active device for a modular session: an open session with confirmed device state is
 * controlled, an open session that is still connecting, reconnecting or powering off is connecting, and a
 * settled loss has no place on the list. Batteries come from the session's own confirmed snapshot, the same
 * way the device screen reads them. The mapping follows the surface projection of [ModularPilotConnection].
 */
internal fun modularListActiveDevice(
    address: String?,
    state: ModularPilotState,
    showOneEarbudBadge: Boolean,
): ActiveDevice? {
    if (address == null) return null
    return when (val connection = state.view.connection) {
        is ModularPilotConnection.Ready -> controlledActiveDevice(address, state, showOneEarbudBadge)

        is ModularPilotConnection.ReadOnly -> controlledActiveDevice(address, state, showOneEarbudBadge).copy(
            state = ActiveDeviceState.ReadOnly,
            readOnlySummaryRes = connection.reason.summaryRes(),
        )

        is ModularPilotConnection.Connecting,
        is ModularPilotConnection.Reconnecting,
        is ModularPilotConnection.PoweringOff,
        -> ActiveDevice(address, ActiveDeviceState.Connecting)

        is ModularPilotConnection.Failed -> ActiveDevice(
            address,
            ActiveDeviceState.Failed,
            failureSummaryRes = connection.failure.summaryRes(),
        )

        is ModularPilotConnection.PoweredOff,
        is ModularPilotConnection.Closed,
        -> null
    }
}

private fun controlledActiveDevice(
    address: String,
    state: ModularPilotState,
    showOneEarbudBadge: Boolean,
): ActiveDevice {
    val values = state.modularListSettings()
    val oneEarbudOnly = isOnlyOneEarbudConnected(values)
    return ActiveDevice(
        macAddress = address,
        state = ActiveDeviceState.Connected,
        batteries = withMissingEarbud(deviceBatteries(values), oneEarbudOnly),
        oneEarbudOnly = oneEarbudOnly && showOneEarbudBadge,
    )
}

/**
 * The device at the top of the list: the one the app is connected or connecting to, otherwise the one the user opened
 * last, otherwise the first saved device.
 */
internal fun featuredDevice(
    devices: List<PairedDevice>,
    activeMacAddress: String?,
    lastMacAddress: String?,
): PairedDevice? = devices.firstOrNull { it.macAddress.equals(activeMacAddress, ignoreCase = true) }
    ?: devices.firstOrNull { it.macAddress.equals(lastMacAddress, ignoreCase = true) }
    ?: devices.firstOrNull()

private val batteryLabels = mapOf(
    ClientBatteryLabel.LEFT to R.string.sound_overview_left,
    ClientBatteryLabel.RIGHT to R.string.sound_overview_right,
    ClientBatteryLabel.CASE to R.string.sound_overview_case,
    ClientBatteryLabel.BATTERY to R.string.sound_overview_battery,
)

private fun ClientBattery.toDeviceBattery(): DeviceBattery =
    DeviceBattery(batteryLabels.getValue(label), value, progress)

fun deviceBatteries(settings: Map<String, Setting>): List<DeviceBattery> =
    clientDeviceBatteries(settings).map { it.toDeviceBattery() }

/**
 * The one system percentage, when Android has one: showing the device levels next to it would repeat the same charge in
 * a coarser scale and look like two different readings.
 */
fun systemBattery(percent: Int, isTws: Boolean): List<DeviceBattery> = listOf(
    DeviceBattery(
        // for a pair the number replaces the per-earbud split, so the label says where it comes from
        label = if (isTws) R.string.sound_overview_battery_android else R.string.sound_overview_battery,
        value = "$percent%",
        progress = (percent / 100f).coerceIn(0f, 1f),
    ),
)

fun withMissingEarbud(batteries: List<DeviceBattery>, oneEarbudOnly: Boolean): List<DeviceBattery> =
    clientWithMissingEarbud(
        batteries.map { battery ->
            ClientBattery(
                batteryLabels.entries.first { it.value == battery.label }.key,
                battery.value,
                battery.progress,
            )
        },
        oneEarbudOnly,
    ).map { it.toDeviceBattery() }

/** Model names start with the brand, which the list shows separately: "Soundcore Liberty 4 Pro". */
internal fun splitBrand(modelName: String): Pair<String?, String> {
    val brand = "Soundcore "
    return if (modelName.startsWith(brand) && modelName.length > brand.length) {
        brand.trim() to modelName.removePrefix(brand)
    } else {
        null to modelName
    }
}
