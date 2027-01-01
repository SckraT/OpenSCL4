package io.github.sckrat.openscl4.widget

/** Keep the deployed spelling for direct updates that skipped the transition build. */
internal fun isPinnedWidgetWorker(name: String, currentName: String): Boolean =
    name == currentName || name == "com.oppzippy.openscq30.widget.InitializePinnedSettingWidget"

/** Only mark success after the launcher accepted a publication; a removed widget is never re-created. */
internal suspend fun initializePinnedWidgetOnce(
    isBound: () -> Boolean,
    isComplete: suspend () -> Boolean,
    publish: suspend () -> Boolean,
    markComplete: suspend () -> Unit,
): Boolean {
    if (!isBound() || isComplete()) return true
    if (!isBound()) return true
    val published = publish()
    if (!isBound()) return true
    if (!published) return false
    markComplete()
    return true
}
