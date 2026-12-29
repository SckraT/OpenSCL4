package com.oppzippy.openscq30.widget

import android.content.Context
import androidx.glance.appwidget.GlanceAppWidgetManager
import com.oppzippy.openscq30.features.modular.ModularPilotSurfacePresenter
import dagger.hilt.android.qualifiers.ApplicationContext
import javax.inject.Inject

class SettingWidgetInitializer @Inject constructor(
    @ApplicationContext private val context: Context,
    private val pilotSurfaces: ModularPilotSurfacePresenter,
) {
    internal suspend fun initialize(appWidgetId: Int): Boolean {
        val glanceId = GlanceAppWidgetManager(context).getGlanceIdBy(appWidgetId)
        val widget = SettingWidget()
        return pilotSurfaces.initializeWidget(
            publish = { surface, revision ->
                widget.updateState(context, glanceId, surface, revision)
            },
            publishDisconnected = { widget.initializeDisconnected(context, glanceId) },
        )
    }
}
