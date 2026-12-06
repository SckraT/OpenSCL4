package com.oppzippy.openscq30.widget

import android.appwidget.AppWidgetManager
import android.content.Context
import android.content.Intent
import androidx.glance.appwidget.GlanceAppWidgetManager
import com.oppzippy.openscq30.features.modular.ModularPilotSurfacePresenter
import com.oppzippy.openscq30.features.soundcoredevice.service.ConnectionStatus
import com.oppzippy.openscq30.features.soundcoredevice.service.DeviceService
import com.oppzippy.openscq30.lib.bindings.OpenScq30Session
import dagger.hilt.android.qualifiers.ApplicationContext
import javax.inject.Inject

class SettingWidgetInitializer @Inject constructor(
    @ApplicationContext private val context: Context,
    private val session: OpenScq30Session,
    private val pilotSurfaces: ModularPilotSurfacePresenter,
) {
    internal suspend fun initialize(
        appWidgetId: Int,
        legacyStatus: () -> ConnectionStatus = { ConnectionStatus.Disconnected },
    ): Boolean {
        val glanceId = GlanceAppWidgetManager(context).getGlanceIdBy(appWidgetId)
        val widget = SettingWidget()
        return pilotSurfaces.initializeWidget(
            publish = { surface, revision ->
                widget.updateState(context, glanceId, surface.toWidgetState(revision))
            },
            publishLegacy = {
                widget.updateConnectionStatus(context, session, legacyStatus(), glanceId, refreshUnchanged = true)
                // A running legacy service can provide its current state even before the activity binds.
                if (DeviceService.isRunning.value) {
                    context.sendBroadcast(
                        Intent(DeviceService.ACTION_UPDATE_WIDGET)
                            .setPackage(context.packageName)
                            .putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, appWidgetId),
                    )
                }
            },
        )
    }
}
