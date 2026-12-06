package com.oppzippy.openscq30.widget

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.util.Log
import androidx.work.CoroutineWorker
import androidx.work.ExistingWorkPolicy
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import androidx.work.await
import androidx.work.workDataOf
import dagger.hilt.EntryPoint
import dagger.hilt.InstallIn
import dagger.hilt.android.EntryPointAccessors
import dagger.hilt.components.SingletonComponent
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch

internal fun requestPinSettingWidget(context: Context): Boolean {
    val manager = AppWidgetManager.getInstance(context)
    if (!manager.isRequestPinAppWidgetSupported) return false

    // The launcher adds EXTRA_APPWIDGET_ID to this explicit, private callback.
    val callback = PendingIntent.getBroadcast(
        context,
        0,
        Intent(context, SettingWidgetPinReceiver::class.java),
        PendingIntent.FLAG_MUTABLE,
    )
    return manager.requestPinAppWidget(ComponentName(context, SettingWidgetReceiver::class.java), null, callback)
}

class SettingWidgetPinReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val id = intent.getIntExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, AppWidgetManager.INVALID_APPWIDGET_ID)
        if (id == AppWidgetManager.INVALID_APPWIDGET_ID) return

        val pendingResult = goAsync()
        val appContext = context.applicationContext
        CoroutineScope(Dispatchers.IO).launch {
            try {
                val request = OneTimeWorkRequestBuilder<InitializePinnedSettingWidget>()
                    .setInputData(workDataOf(AppWidgetManager.EXTRA_APPWIDGET_ID to id))
                    .build()
                WorkManager.getInstance(appContext)
                    .enqueueUniqueWork("setting-widget-initialization-$id", ExistingWorkPolicy.KEEP, request)
                    .await()
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (failure: Exception) {
                Log.w(SettingWidget.TAG, "could not schedule widget initialization: " + failure.javaClass.simpleName)
            } finally {
                pendingResult.finish()
            }
        }
    }
}

class InitializePinnedSettingWidget(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
    @EntryPoint
    @InstallIn(SingletonComponent::class)
    interface Dependencies {
        fun settingWidgetInitializer(): SettingWidgetInitializer
    }

    override suspend fun doWork(): Result {
        val id = inputData.getInt(AppWidgetManager.EXTRA_APPWIDGET_ID, AppWidgetManager.INVALID_APPWIDGET_ID)
        val context = applicationContext
        val provider = ComponentName(context, SettingWidgetReceiver::class.java)
        // The widget may have been removed before a retry ran.
        if (AppWidgetManager.getInstance(context).getAppWidgetInfo(id)?.provider != provider) {
            return Result.success()
        }
        return try {
            val initializer = EntryPointAccessors.fromApplication(context, Dependencies::class.java)
                .settingWidgetInitializer()
            if (initializer.initialize(id)) Result.success() else Result.retry()
        } catch (cancellation: CancellationException) {
            throw cancellation
        } catch (failure: Exception) {
            Log.w(SettingWidget.TAG, "could not initialize pinned widget: " + failure.javaClass.simpleName)
            Result.retry()
        }
    }
}
