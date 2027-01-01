package io.github.sckrat.openscl4.lib.wrapper

import io.github.sckrat.openscl4.lib.bindings.AvailabilityReason
import io.github.sckrat.openscl4.lib.bindings.ClientSettingAvailability

fun ClientSettingAvailability.isAvailable(): Boolean = this is ClientSettingAvailability.Available

fun ClientSettingAvailability.blockedReason(): AvailabilityReason? = when (this) {
    ClientSettingAvailability.Available -> null
    is ClientSettingAvailability.ReadOnly -> reason
    is ClientSettingAvailability.Unavailable -> reason
}
