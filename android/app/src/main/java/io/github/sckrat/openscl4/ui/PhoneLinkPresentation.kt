package io.github.sckrat.openscl4.ui

import androidx.annotation.StringRes
import io.github.sckrat.openscl4.R
import io.github.sckrat.openscl4.features.modular.SessionConnection
import io.github.sckrat.openscl4.features.modular.statusRes
import io.github.sckrat.openscl4.ui.deviceselection.ActiveDevice
import io.github.sckrat.openscl4.ui.deviceselection.ActiveDeviceState

/**
 * Presentation of the device card under the phone-link gate.
 *
 * The gate keeps the last confirmed snapshot for the read-only screens, but the card must not claim a
 * live connection, current battery or current firmware while the phone has no Bluetooth link. An
 * unblocked gate keeps the existing connected presentation.
 */
internal data class PhoneLinkDevicePresentation(
    val state: ActiveDeviceState?,
    val showBatteries: Boolean,
    val showFirmware: Boolean,
    val showStaleStateNotice: Boolean,
)

internal fun phoneLinkDevicePresentation(
    phoneLinkBlocked: Boolean,
    phoneLinkSyncing: Boolean,
): PhoneLinkDevicePresentation = if (phoneLinkBlocked) {
    PhoneLinkDevicePresentation(
        state = if (phoneLinkSyncing) ActiveDeviceState.Connecting else null,
        showBatteries = false,
        showFirmware = false,
        showStaleStateNotice = true,
    )
} else {
    PhoneLinkDevicePresentation(
        state = ActiveDeviceState.Connected,
        showBatteries = true,
        showFirmware = true,
        showStaleStateNotice = false,
    )
}

/** Values of the demo's confirmed-state card that still describe the current connection. */
internal data class SessionSnapshotPresentation(
    val showFirmware: Boolean,
    val showBatteries: Boolean,
    val showCharging: Boolean,
    val showStaleStateNotice: Boolean,
)

internal fun sessionSnapshotPresentation(phoneLinkBlocked: Boolean): SessionSnapshotPresentation =
    if (phoneLinkBlocked) {
        SessionSnapshotPresentation(
            showFirmware = false,
            showBatteries = false,
            showCharging = false,
            showStaleStateNotice = true,
        )
    } else {
        SessionSnapshotPresentation(
            showFirmware = true,
            showBatteries = true,
            showCharging = true,
            showStaleStateNotice = false,
        )
    }

/** The status line of the demo connection card; the gate wins over the retained Ready snapshot. */
@StringRes
internal fun sessionConnectionStatusRes(
    connection: SessionConnection,
    phoneLinkBlocked: Boolean,
    phoneLinkSyncing: Boolean,
): Int = when {
    phoneLinkSyncing && connection.isSettledAfterPhoneLinkReturn() -> connection.statusRes()
    phoneLinkBlocked && phoneLinkSyncing -> R.string.session_status_reconnecting
    phoneLinkBlocked -> R.string.sound_device_not_connected
    else -> connection.statusRes()
}

internal fun showPhoneLinkBanner(
    connection: SessionConnection,
    phoneLinkBlocked: Boolean,
    phoneLinkSyncing: Boolean,
): Boolean = phoneLinkBlocked && !(phoneLinkSyncing && connection.isSettledAfterPhoneLinkReturn())

private fun SessionConnection.isSettledAfterPhoneLinkReturn(): Boolean =
    this is SessionConnection.Failed || this is SessionConnection.ReadOnly

/** A finished recovery keeps its cause and action, while the gate suppresses stale device readings. */
internal fun phoneLinkGatedActiveDevice(
    address: String?,
    phoneLinkBlocked: Boolean,
    phoneLinkSyncing: Boolean,
    connected: ActiveDevice?,
): ActiveDevice? = when {
    address == null -> null

    phoneLinkBlocked && phoneLinkSyncing && connected != null &&
        (connected.state == ActiveDeviceState.Failed || connected.state == ActiveDeviceState.ReadOnly) ->
        connected.copy(batteries = emptyList(), oneEarbudOnly = false)

    phoneLinkBlocked && phoneLinkSyncing -> ActiveDevice(address, ActiveDeviceState.Connecting)

    phoneLinkBlocked -> null

    else -> connected
}
