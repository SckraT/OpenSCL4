package io.github.sckrat.openscl4.ui.deviceselection

import io.github.sckrat.openscl4.features.phonelink.BluetoothAccess
import io.github.sckrat.openscl4.features.phonelink.PhoneBluetoothLink
import io.github.sckrat.openscl4.features.phonelink.PhoneLinkReducer
import io.github.sckrat.openscl4.features.phonelink.PhoneLinkSignals
import io.github.sckrat.openscl4.features.phonelink.PhoneLinkSnapshot
import io.github.sckrat.openscl4.features.phonelink.canonicalMacAddress
import io.github.sckrat.openscl4.lib.wrapper.PairedDevice

object DeviceListPresenter {
    fun present(
        devices: List<PairedDevice>,
        phoneLink: PhoneLinkSignals,
        appControl: AppControlSnapshot,
        lastDeviceMacAddress: String? = null,
        isLoading: Boolean = false,
        featuredMacAddress: String? = null,
    ): DeviceListState {
        val links = PhoneLinkReducer.reduce(
            access = phoneLink.access,
            profileAddresses = phoneLink.profileAddresses,
            aclAddresses = phoneLink.aclAddresses,
            controlledAddress = appControl.macAddress.takeIf { appControl.phase == AppControl.Controlling },
            disconnectedAddresses = phoneLink.disconnectedAddresses,
            audioDisconnectedAddresses = phoneLink.audioDisconnectedAddresses,
        )
        val featuredDevice = featuredMacAddress
            ?.let { pinned -> devices.firstOrNull { sameMacAddress(it.macAddress, pinned) } }
            ?: featuredDevice(devices, links, appControl, lastDeviceMacAddress)
        return DeviceListState(
            access = links.access,
            featured = featuredDevice?.let { rowState(it, links, appControl, phoneLink.audioDisconnectedAddresses) },
            others = devices.filterNot { it == featuredDevice }
                .map { rowState(it, links, appControl, phoneLink.audioDisconnectedAddresses) },
            isLoading = isLoading,
        )
    }

    private fun rowState(
        device: PairedDevice,
        links: PhoneLinkSnapshot,
        appControl: AppControlSnapshot,
        audioDisconnectedAddresses: Set<String>,
    ): DeviceRowState {
        if (device.isDemo) {
            return DeviceRowState(
                device = device,
                link = PhoneBluetoothLink.Unknown,
                control = AppControl.NotControlling,
                status = DeviceRowStatus.Demo,
                linkBadge = LinkBadge.Unknown,
                controlBadge = ControlBadge.Unavailable,
                tapAction = TapAction.Open,
            )
        }

        val audioDisconnected = canonicalMacAddress(device.macAddress) in audioDisconnectedAddresses
        val control = if (audioDisconnected) AppControl.NotControlling else appControl.phaseOf(device.macAddress)
        val failureSummaryRes = appControl.failureSummaryRes?.takeIf { control == AppControl.Controlling }
        val readOnlySummaryRes = appControl.readOnlySummaryRes?.takeIf { control == AppControl.Controlling }
        val link = links.linkOf(device.macAddress)
        return DeviceRowState(
            device = device,
            link = link,
            control = control,
            status = if (readOnlySummaryRes != null) DeviceRowStatus.ReadOnly else statusOf(control, link),
            linkBadge = linkBadgeOf(link, control),
            controlBadge = if (readOnlySummaryRes != null) {
                ControlBadge.ReadOnly
            } else {
                controlBadgeOf(control, failureSummaryRes != null)
            },
            tapAction = if (audioDisconnected && links.access == BluetoothAccess.Ready) {
                TapAction.None
            } else {
                tapActionOf(control, links.access, failureSummaryRes != null)
            },
            failureSummaryRes = failureSummaryRes,
            readOnlySummaryRes = readOnlySummaryRes,
        )
    }

    private fun statusOf(control: AppControl, link: PhoneBluetoothLink): DeviceRowStatus = when {
        control == AppControl.Controlling -> DeviceRowStatus.Connected
        control == AppControl.Connecting -> DeviceRowStatus.Connecting
        link == PhoneBluetoothLink.Linked -> DeviceRowStatus.LinkedWithoutControl
        link == PhoneBluetoothLink.NotLinked -> DeviceRowStatus.NotConnected
        else -> DeviceRowStatus.BluetoothUnknown
    }

    private fun linkBadgeOf(link: PhoneBluetoothLink, control: AppControl): LinkBadge = when {
        link == PhoneBluetoothLink.Linked -> LinkBadge.Linked
        link == PhoneBluetoothLink.NotLinked -> LinkBadge.NotLinked
        control == AppControl.Controlling -> LinkBadge.Unconfirmed
        else -> LinkBadge.Unknown
    }

    private fun controlBadgeOf(control: AppControl, failed: Boolean): ControlBadge = when {
        failed -> ControlBadge.Unavailable
        control == AppControl.Controlling -> ControlBadge.Active
        control == AppControl.Connecting -> ControlBadge.Connecting
        else -> ControlBadge.Unavailable
    }

    private fun tapActionOf(control: AppControl, access: BluetoothAccess, failed: Boolean): TapAction = when {
        control == AppControl.Controlling && failed -> TapAction.Retry
        control == AppControl.Controlling -> TapAction.Open
        control == AppControl.Connecting -> TapAction.None
        access != BluetoothAccess.Ready -> TapAction.ResolveBluetoothAccess
        else -> TapAction.Connect
    }

    private fun featuredDevice(
        devices: List<PairedDevice>,
        links: PhoneLinkSnapshot,
        appControl: AppControlSnapshot,
        lastDeviceMacAddress: String?,
    ): PairedDevice? {
        devices.firstOrNull { appControl.phaseOf(it.macAddress) != AppControl.NotControlling }?.let { return it }

        val linked = devices.filter {
            !it.isDemo && links.linkOf(it.macAddress) == PhoneBluetoothLink.Linked
        }
        linked.firstOrNull { sameMacAddress(it.macAddress, lastDeviceMacAddress) }?.let { return it }
        linked.firstOrNull()?.let { return it }

        devices.firstOrNull { sameMacAddress(it.macAddress, lastDeviceMacAddress) }?.let { return it }
        return devices.firstOrNull()
    }

    private fun sameMacAddress(left: String, right: String?): Boolean =
        right != null && canonicalMacAddress(left) == canonicalMacAddress(right)
}
