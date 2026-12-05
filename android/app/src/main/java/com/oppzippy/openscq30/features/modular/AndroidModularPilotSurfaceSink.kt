package com.oppzippy.openscq30.features.modular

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
import com.oppzippy.openscq30.lib.bindings.OpenScq30Session
import com.oppzippy.openscq30.widget.SettingWidget
import com.oppzippy.openscq30.widget.SettingWidgetState
import com.oppzippy.openscq30.widget.toWidgetState
import dagger.hilt.android.qualifiers.ApplicationContext
import javax.inject.Inject
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * The Android sink of the shared pilot surface projection.
 *
 * It reuses the device notification, the existing settings widget and the existing LDAC tile; no new
 * user-facing surface is created. The notification uses the device service's channel and id, so at most one
 * device notification exists: while the legacy service runs it owns that id and the presenter suppresses the
 * modular surfaces; when it stops, the presenter presents the current shared state again. The notification
 * is not ongoing, so a stale notification cannot outlive the process that owns the session.
 *
 * The notification and the widget expose the explicit Disconnect action and the Retry action of a lost
 * session through [ModularPilotActionReceiver], which hands them to the coordinator that owns the session
 * and publishes the resulting typed state through the same shared flow. Addresses and serial numbers never
 * enter the projection, so none of the surfaces can reveal one.
 */
class AndroidModularPilotSurfaceSink @Inject constructor(
    @ApplicationContext private val context: Context,
    private val session: OpenScq30Session,
) : ModularPilotSurfaceSink {
    private val notificationManager = context.getSystemService(NotificationManager::class.java)

    override suspend fun present(surface: ModularPilotSurface) {
        ModularPilotTile.update(surface)
        if (surface is ModularPilotSurface.Suppressed) {
            // The legacy device service owns the notification, the widget and the tile while it runs.
            return
        }
        updateWidget(surface)
        presentNotification(surface)
        LdacTileService.requestUpdate(context)
    }

    private suspend fun updateWidget(surface: ModularPilotSurface) {
        val state = if (surface is ModularPilotSurface.Inactive) {
            SettingWidgetState.Disconnected(
                pairedDevices = withContext(Dispatchers.IO) { session.pairedDevices() },
            )
        } else {
            surface.toWidgetState()
        }
        SettingWidget().updateState(context, state)
    }

    private fun presentNotification(surface: ModularPilotSurface) {
        val notification = notificationFor(surface)
        if (notification == null) {
            notificationManager.cancel(DeviceService.NOTIFICATION_ID)
            return
        }
        ensureChannel()
        notificationManager.notify(DeviceService.NOTIFICATION_ID, notification)
    }

    private fun notificationFor(surface: ModularPilotSurface): android.app.Notification? {
        val label = surface.deviceLabel ?: context.getString(R.string.modular_pilot_surface_unknown_device)
        val title = when (surface) {
            is ModularPilotSurface.Inactive -> return null

            is ModularPilotSurface.Suppressed -> return null

            is ModularPilotSurface.Connecting ->
                context.getString(R.string.modular_pilot_notification_connecting, label)

            is ModularPilotSurface.Ready -> context.getString(R.string.modular_pilot_notification_connected, label)

            is ModularPilotSurface.Reconnecting ->
                context.getString(R.string.modular_pilot_notification_reconnecting, label)

            is ModularPilotSurface.Lost -> context.getString(R.string.modular_pilot_notification_lost, label)
        }
        val confirmedValues = when (surface) {
            is ModularPilotSurface.Ready -> surface.confirmedValueLines()

            is ModularPilotSurface.Reconnecting -> surface.confirmedValueLines()

            is ModularPilotSurface.Inactive,
            is ModularPilotSurface.Suppressed,
            is ModularPilotSurface.Connecting,
            is ModularPilotSurface.Lost,
            -> emptyList()
        }
        val status = when (surface) {
            is ModularPilotSurface.Reconnecting -> context.getString(R.string.modular_pilot_status_reconnecting)

            is ModularPilotSurface.Lost -> context.getString(
                R.string.modular_pilot_status_failed,
            ) + surface.failure.failureLine()

            is ModularPilotSurface.Connecting -> context.getString(R.string.modular_pilot_status_connecting)

            is ModularPilotSurface.Inactive,
            is ModularPilotSurface.Suppressed,
            is ModularPilotSurface.Ready,
            -> null
        }
        val text = (confirmedValues + listOfNotNull(status)).joinToString("\n").ifBlank { null }

        val openApp = PendingIntent.getActivity(
            context,
            0,
            Intent(context, MainActivity::class.java).apply { addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP) },
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val builder = NotificationCompat.Builder(context, DeviceService.NOTIFICATION_CHANNEL_ID)
            .setOnlyAlertOnce(true)
            .setSmallIcon(R.drawable.openscq30_logo_foreground)
            .setContentTitle(title)
            .setContentText(text)
            .setContentIntent(openApp)
            .addAction(
                R.drawable.baseline_headset_off_24,
                context.getString(R.string.modular_pilot_notification_disconnect),
                PendingIntent.getBroadcast(
                    context,
                    ACTION_REQUEST_DISCONNECT,
                    ModularPilotActionReceiver.disconnectIntent(context),
                    PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
                ),
            )
        if (surface is ModularPilotSurface.Lost) {
            builder.addAction(
                R.drawable.update_24px,
                context.getString(R.string.modular_pilot_notification_retry),
                PendingIntent.getBroadcast(
                    context,
                    ACTION_REQUEST_RETRY,
                    ModularPilotActionReceiver.retryIntent(context),
                    PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
                ),
            )
        }
        return builder.build()
    }

    private fun ModularPilotSurface.Ready.confirmedValueLines(): List<String> = listOfNotNull(
        mode?.let {
            context.getString(R.string.modular_pilot_notification_mode, context.getString(it.summaryRes()))
        },
        ldac?.let {
            context.getString(
                R.string.modular_pilot_notification_ldac,
                context.getString(if (it) R.string.modular_pilot_ldac_on else R.string.modular_pilot_ldac_off),
            )
        },
    )

    private fun ModularPilotSurface.Reconnecting.confirmedValueLines(): List<String> = listOfNotNull(
        mode?.let {
            context.getString(R.string.modular_pilot_notification_mode, context.getString(it.summaryRes()))
        },
        ldac?.let {
            context.getString(
                R.string.modular_pilot_notification_ldac,
                context.getString(if (it) R.string.modular_pilot_ldac_on else R.string.modular_pilot_ldac_off),
            )
        },
        failure.failureLine().trim().ifBlank { null },
    )

    private fun ModularPilotFailure.failureLine(): String = "\n" + context.getString(summaryRes())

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

    private companion object {
        const val ACTION_REQUEST_DISCONNECT = 1
        const val ACTION_REQUEST_RETRY = 2
    }
}
