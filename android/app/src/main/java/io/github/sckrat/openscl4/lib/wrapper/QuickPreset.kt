package io.github.sckrat.openscl4.lib.wrapper

import kotlinx.serialization.Serializable

@Serializable
data class QuickPreset(
    val name: String,
    val fields: List<QuickPresetField>,
    /** The persisted revision of the stored record; 0 for presets from sources without revisions. */
    val revision: Long = 0L,
)

@Serializable
data class QuickPresetField(val settingId: String, val value: Value, val isEnabled: Boolean)
