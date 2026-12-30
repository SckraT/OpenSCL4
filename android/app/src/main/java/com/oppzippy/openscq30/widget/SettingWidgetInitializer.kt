package com.oppzippy.openscq30.widget

import android.appwidget.AppWidgetManager
import android.content.ComponentName
import android.content.Context
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.booleanPreferencesKey
import androidx.glance.appwidget.GlanceAppWidgetManager
import androidx.glance.appwidget.state.getAppWidgetState
import androidx.glance.appwidget.state.updateAppWidgetState
import com.oppzippy.openscq30.features.modular.ModularPilotSurfacePresenter
import dagger.hilt.android.qualifiers.ApplicationContext
import javax.inject.Inject
import javax.inject.Singleton
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

@Singleton
class SettingWidgetInitializer @Inject constructor(
    @ApplicationContext private val context: Context,
    private val pilotSurfaces: ModularPilotSurfacePresenter,
) {
    private val pinnedInitialization = Mutex()

    /** The unique WorkManager request is at-least-once. Its completion flag belongs to that widget's preferences. */
    internal suspend fun initializePinned(appWidgetId: Int): Boolean = pinnedInitialization.withLock {
        val manager = GlanceAppWidgetManager(context)
        val provider = ComponentName(context, SettingWidgetReceiver::class.java)
        val isBound = {
            AppWidgetManager.getInstance(context).getAppWidgetInfo(appWidgetId)?.provider == provider
        }
        if (!isBound()) return@withLock true
        val glanceId = manager.getGlanceIdBy(appWidgetId)
        initializePinnedWidgetOnce(
            isBound = isBound,
            isComplete = {
                val preferences = SettingWidget().getAppWidgetState<Preferences>(context, glanceId)
                preferences[pinnedInitializationComplete] == true
            },
            publish = { initialize(appWidgetId) },
            markComplete = { updateAppWidgetState(context, glanceId) { it[pinnedInitializationComplete] = true } },
        )
    }

    internal suspend fun initialize(appWidgetId: Int): Boolean {
        val glanceId = GlanceAppWidgetManager(context).getGlanceIdBy(appWidgetId)
        val widget = SettingWidget()
        return pilotSurfaces.initializeWidget(
            publish = { surface, revision ->
                widget.updateState(context, glanceId, surface, revision)
            },
            publishDisconnected = { sequence -> widget.initializeDisconnected(context, glanceId, sequence) },
        )
    }
}

internal val pinnedInitializationComplete = booleanPreferencesKey("pinnedInitializationComplete")
