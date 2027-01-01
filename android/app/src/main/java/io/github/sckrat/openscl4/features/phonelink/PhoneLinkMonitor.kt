package io.github.sckrat.openscl4.features.phonelink

import kotlinx.coroutines.flow.StateFlow

/**
 * Shared phone-link observations for the device list and control gates. [start] seeds a profile scan and subscribes
 * to ACL and audio-profile events. [refresh] re-runs the profile scan, for example when the device list resumes.
 */
interface PhoneLinkMonitor {
    val snapshot: StateFlow<PhoneLinkSignals>

    fun start()

    fun stop()

    fun refresh()
}
