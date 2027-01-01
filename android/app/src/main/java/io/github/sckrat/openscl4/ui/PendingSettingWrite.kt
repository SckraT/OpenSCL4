package io.github.sckrat.openscl4.ui

import io.github.sckrat.openscl4.lib.wrapper.Value

data class PendingSettingWrite(val requestedValue: Value, val batchId: Long)
