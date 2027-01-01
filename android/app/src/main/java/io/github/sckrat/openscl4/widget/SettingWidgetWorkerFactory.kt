package io.github.sckrat.openscl4.widget

import android.content.Context
import androidx.work.ListenableWorker
import androidx.work.WorkerFactory
import androidx.work.WorkerParameters

/** WorkManager persists a worker class name, not a component name or a Kotlin symbol. */
internal class SettingWidgetWorkerFactory : WorkerFactory() {
    override fun createWorker(
        appContext: Context,
        workerClassName: String,
        workerParameters: WorkerParameters,
    ): ListenableWorker? = if (isPinnedWidgetWorker(workerClassName, InitializePinnedSettingWidget::class.java.name)) {
        InitializePinnedSettingWidget(appContext, workerParameters)
    } else {
        // Glance and WorkManager retain their own workers and default reflection fallback.
        null
    }
}
