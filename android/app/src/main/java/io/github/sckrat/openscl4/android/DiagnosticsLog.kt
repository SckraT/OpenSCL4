package io.github.sckrat.openscl4.android

import android.util.Log

/**
 * State-change diagnostics for connection troubleshooting.
 *
 * Callers pass only typed states, enums and counters; device addresses, serial numbers, secrets and
 * private paths stay out. Writing is skipped on the host JVM so unit tests exercise the gate and the
 * coordinator without the Android logging stub.
 */
internal object DiagnosticsLog {
    private val logcat: Boolean = System.getProperty("java.vm.name").orEmpty().let {
        it == "Dalvik" || it.startsWith("ART")
    } || System.getProperty("java.runtime.name").orEmpty() == "Android Runtime"

    fun info(tag: String, message: String) {
        if (logcat) {
            Log.i(tag, message)
        }
    }
}
