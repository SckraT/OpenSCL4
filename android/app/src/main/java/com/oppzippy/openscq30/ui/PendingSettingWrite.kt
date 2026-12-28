package com.oppzippy.openscq30.ui

import com.oppzippy.openscq30.lib.wrapper.Value

data class PendingSettingWrite(val requestedValue: Value, val generation: Long)
