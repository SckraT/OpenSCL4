package com.oppzippy.openscq30.features.modular

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import androidx.core.app.NotificationCompat
import com.oppzippy.openscq30.MainActivity
import com.oppzippy.openscq30.R
import com.oppzippy.openscq30.features.quicksettings.LdacTileService
import com.oppzippy.openscq30.features.soundcoredevice.service.DeviceService
import com.oppzippy.openscq30.widget.SettingWidget
import dagger.hilt.android.qualifiers.ApplicationContext
import javax.inject.Inject

/**
 * The Android sink of the shared pilot surface projection.
 *
 * It reuses the existing notification channel, the existing settings widget and the existing LDAC tile;
 * no new user-facing surface is created. The notification is only posted while the legacy device service is
 * not running, so the preview never shows two device notifications for the same device at once; the legacy
 * path is switched off in #278/#279. Addresses and serial numbers never enter the projection, so none of the
 * three surfaces can reveal one.
 */
class AndroidModularPilotSurfaceSink @Inject constructor(@ApplicationContext private val context: Context) :
    ModularPilotSurfaceSink {
    private val notificationManager = context.getSystemService(NotificationManager::class.java)

    override suspend fun present(surface: ModularPilotSurface) {
        ModularPilotTile.update(surface)
        SettingWidget().updateModularSurface(context, surface)
        presentNotification(surface)
        LdacTileService.requestUpdate(context)
    }

    private fun presentNotification(surface: ModularPilotSurface) {
        val notification = notificationFor(surface)
        if (notification == null) {
            notificationManager.cancel(NOTIFICATION_ID)
            return
        }
        // The legacy service owns the device notification while it runs; both paths coexist until #278/#279.
        if (DeviceService.isRunning.value) {
            notificationManager.cancel(NOTIFICATION_ID)
            return
        }
        ensureChannel()
        notificationManager.notify(NOTIFICATION_ID, notification)
    }

    private fun notificationFor(surface: ModularPilotSurface): Notification? {
        val label = surface.deviceLabel() ?: context.getString(R.string.modular_pilot_surface_unknown_device)
        val title = when (surface) {
            is ModularPilotSurface.Inactive -> return null

            is ModularPilotSurface.Connecting ->
                context.getString(R.string.modular_pilot_notification_connecting, label)

            is ModularPilotSurface.Ready -> context.getString(R.string.modular_pilot_notification_connected, label)

            is ModularPilotSurface.Reconnecting ->
                context.getString(R.string.modular_pilot_notification_reconnecting, label)

            is ModularPilotSurface.Lost -> context.getString(R.string.modular_pilot_notification_lost, label)
        }
        val text = when (surface) {
            is ModularPilotSurface.Ready -> listOfNotNull(
                surface.mode?.let {
                    context.getString(R.string.modular_pilot_notification_mode, context.getString(it.summaryRes()))
                },
                surface.ldac?.let {
                    context.getString(
                        R.string.modular_pilot_notification_ldac,
                        context.getString(if (it) R.string.modular_pilot_ldac_on else R.string.modular_pilot_ldac_off),
                    )
                },
            ).joinToString("\n").ifBlank { null }

            is ModularPilotSurface.Reconnecting -> context.getString(R.string.modular_pilot_status_reconnecting)

            is ModularPilotSurface.Lost -> context.getString(R.string.modular_pilot_status_failed)

            is ModularPilotSurface.Connecting -> context.getString(R.string.modular_pilot_status_connecting)

            is ModularPilotSurface.Inactive -> null
        }
        val openApp = PendingIntent.getActivity(
            context,
            0,
            Intent(context, MainActivity::class.java).apply { addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP) },
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        return NotificationCompat.Builder(context, DeviceService.NOTIFICATION_CHANNEL_ID)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setSmallIcon(R.drawable.openscq30_logo_foreground)
            .setContentTitle(title)
            .setContentText(text)
            .setContentIntent(openApp)
            .build()
    }

    private fun ensureChannel() {
        val channel = NotificationChannel(
            DeviceService.NOTIFICATION_CHANNEL_ID,
            context.getString(R.string.modular_pilot_notification_channel),
            NotificationManager.IMPORTANCE_LOW,
        )
        channel.enableVibration(false)
        channel.enableLights(false)
        channel.setSound(null, null)
        notificationManager.createNotificationChannel(channel)
    }

    private fun ModularPilotSurface.deviceLabel(): String? = when (this) {
        is ModularPilotSurface.Connecting -> deviceLabel
        is ModularPilotSurface.Ready -> deviceLabel
        is ModularPilotSurface.Reconnecting -> deviceLabel
        is ModularPilotSurface.Lost -> deviceLabel
        is ModularPilotSurface.Inactive -> null
    }

    private companion object {
        /** A second notification id, so the legacy service keeps ownership of its own notification. */
        const val NOTIFICATION_ID = 2
    }
}
