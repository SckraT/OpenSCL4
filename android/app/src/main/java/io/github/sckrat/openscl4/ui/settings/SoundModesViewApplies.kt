package io.github.sckrat.openscl4.ui.settings

import io.github.sckrat.openscl4.lib.wrapper.Setting
import io.github.sckrat.openscl4.ui.sound.supportsSoundModeScale

/**
 * Whether the sound mode view setting applies: only a device the scale can show has two views to choose between.
 * With nothing connected there is nothing to choose for, since the choice belongs to a device.
 */
internal fun soundModesViewApplies(model: String?, values: Map<String, Setting>): Boolean =
    model != null && supportsSoundModeScale(model, values)
