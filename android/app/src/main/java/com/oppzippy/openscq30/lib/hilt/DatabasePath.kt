package com.oppzippy.openscq30.lib.hilt

import android.content.Context
import kotlin.io.path.Path
import kotlin.io.path.pathString

/** The deployed SQLite path for saved devices and 1.x profile import. */
internal fun openscq30DatabasePath(context: Context): String =
    Path(context.applicationInfo.dataDir).resolve("openscq30_lib.sqlite").pathString
