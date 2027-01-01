package io.github.sckrat.openscl4.ui.sound

import androidx.annotation.StringRes
import androidx.compose.runtime.staticCompositionLocalOf
import io.github.sckrat.openscl4.R
import io.github.sckrat.openscl4.lib.bindings.AvailabilityReason
import io.github.sckrat.openscl4.lib.bindings.ClientSettingAvailability
import io.github.sckrat.openscl4.lib.bindings.ClientSettingControl
import io.github.sckrat.openscl4.lib.bindings.ClientSettingsPresentation
import io.github.sckrat.openscl4.lib.bindings.clientSettingsPresentation
import io.github.sckrat.openscl4.lib.wrapper.Setting

internal const val EQUALIZER_AVAILABILITY_ID = "volumeAdjustments"

/** Include the equalizer even when the device stops reporting its settings with one earbud connected. */
internal fun settingsPresentation(values: Map<String, Setting>): ClientSettingsPresentation =
    clientSettingsPresentation(values, listOf(EQUALIZER_AVAILABILITY_ID))

/**
 * Availability from the device settings screen's snapshot. A setting without an entry has no device state behind it,
 * so it is read through [settingAvailability] instead of looking available.
 */
internal val LocalSettingAvailability = staticCompositionLocalOf<Map<String, ClientSettingAvailability>> {
    emptyMap()
}

internal val LocalSettingControls = staticCompositionLocalOf<Map<String, ClientSettingControl>> { emptyMap() }

/**
 * Availability of [settingId] from what the composition provides. Without device data the setting is not
 * [ClientSettingAvailability.Available]: a control must not look changeable before the device state backs it.
 */
internal fun settingAvailability(
    availability: Map<String, ClientSettingAvailability>,
    settingId: String,
): ClientSettingAvailability = availability[settingId]
    ?: ClientSettingAvailability.Unavailable(AvailabilityReason.NO_DEVICE_STATE)

@StringRes
internal fun availabilityReasonText(reason: AvailabilityReason): Int = when (reason) {
    AvailabilityReason.REQUIRES_BOTH_EARBUDS -> R.string.setting_availability_requires_both_earbuds
    AvailabilityReason.NO_READ_BACK -> R.string.setting_availability_no_read_back
    AvailabilityReason.NO_DEVICE_STATE -> R.string.setting_availability_no_device_state
    AvailabilityReason.MODEL_WITHOUT_WRITE -> R.string.setting_availability_model_without_write
}
