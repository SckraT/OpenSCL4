package io.github.sckrat.openscl4.ui.deviceselection

import androidx.annotation.StringRes
import io.github.sckrat.openscl4.features.phonelink.BluetoothAccess
import io.github.sckrat.openscl4.features.phonelink.PhoneBluetoothLink
import io.github.sckrat.openscl4.features.phonelink.canonicalMacAddress
import io.github.sckrat.openscl4.lib.wrapper.PairedDevice

/** Whether OpenSCL4 currently controls a device. */
enum class AppControl { Controlling, Connecting, NotControlling }

/** The app-control axis, derived from the connection status. */
data class AppControlSnapshot(
    val macAddress: String? = null,
    val phase: AppControl = AppControl.NotControlling,
    @StringRes val failureSummaryRes: Int? = null,
    @StringRes val readOnlySummaryRes: Int? = null,
)

/** The phase for one device, or [AppControl.NotControlling] when another device is controlled. */
fun AppControlSnapshot.phaseOf(macAddress: String): AppControl {
    val controlledMacAddress = this.macAddress ?: return AppControl.NotControlling
    return if (canonicalMacAddress(controlledMacAddress) == canonicalMacAddress(macAddress)) {
        phase
    } else {
        AppControl.NotControlling
    }
}

/** The combined line shown on a row that is not the featured card. */
enum class DeviceRowStatus {
    Connected,
    Connecting,
    ReadOnly,
    LinkedWithoutControl,
    NotConnected,
    BluetoothUnknown,
    Demo,
}

/** The phone-link badge on the featured card. */
enum class LinkBadge { Linked, NotLinked, Unknown, Unconfirmed }

/** The app-control badge on the featured card. */
enum class ControlBadge { Active, Connecting, ReadOnly, Unavailable }

/** The action a tap on a device should take. */
enum class TapAction { Open, Connect, None, ResolveBluetoothAccess, Retry }

data class DeviceRowState(
    val device: PairedDevice,
    val link: PhoneBluetoothLink,
    val control: AppControl,
    val status: DeviceRowStatus,
    val linkBadge: LinkBadge,
    val controlBadge: ControlBadge,
    val tapAction: TapAction,
    /** Why the app-control session failed, when it did; the card shows it and offers Retry. */
    @StringRes val failureSummaryRes: Int? = null,
    @StringRes val readOnlySummaryRes: Int? = null,
)

data class DeviceListState(
    val access: BluetoothAccess,
    val featured: DeviceRowState?,
    val others: List<DeviceRowState>,
    val isLoading: Boolean = false,
)
