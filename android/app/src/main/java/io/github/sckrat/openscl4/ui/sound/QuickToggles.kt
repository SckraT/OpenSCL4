package io.github.sckrat.openscl4.ui.sound

import io.github.sckrat.openscl4.lib.bindings.clientQuickToggleIds

internal fun quickToggleIds(stored: String?, available: List<String>): List<String> =
    clientQuickToggleIds(stored?.split(','), available)
