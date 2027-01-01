package io.github.sckrat.openscl4.ui.sound

import io.github.sckrat.openscl4.lib.bindings.clientEqualizerOpensItsPage
import io.github.sckrat.openscl4.lib.bindings.clientIsTws
import io.github.sckrat.openscl4.lib.wrapper.Setting

internal fun isTws(values: Map<String, Setting>): Boolean = clientIsTws(values)

internal fun equalizerOpensItsPage(categorySettingIds: Collection<String>, oneEarbudOnly: Boolean): Boolean =
    clientEqualizerOpensItsPage(categorySettingIds.toList(), oneEarbudOnly)
