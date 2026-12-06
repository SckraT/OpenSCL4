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
import com.oppzippy.openscq30.widget.toWidgetState
import dagger.hilt.android.qualifiers.ApplicationContext
import javax.inject.Inject
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * The Android sink of the shared pilot surface projection.
 *
 * It reuses the device notification channel and id, the existing settings widget and the existing LDAC
 * tile; no new user-facing surface is created. The modular pilot has no foreground service before
 * #276/#278, so the legacy `NotificationBuilder` (scoped to the legacy foreground service and its
 * `ConnectionStatus` model) cannot carry this state; this sink renders the same device notification on the
 * same channel and id while the legacy service is stopped. While the legacy service runs, the presenter
 * sends [ModularPilotSurface.Suppressed] and this sink leaves the notification, widget and tile to it.
 *
 * Each notification and widget action is built from the published revision (sequence) and the session token
 * that published it; the receiver's intent data URI is unique per revision, so an action of a replaced
 * session cannot inherit a newer request's extras. A disconnect or loss only clears a persisted *modular*
 * widget state: the legacy widget keeps its paired-device list across a process restart.
 *
 * Only the public model code and confirmed setting values enter the projection; a widget state never
 * carries a Bluetooth address or serial number, and the fallback names are localized resources.
 */
class AndroidModularPilotSurfaceSink @Inject constructor(@ApplicationContext private val context: Context) :
    ModularPilotSurfaceSink {
    private val notificationManager = context.getSystemService(NotificationManager::class.java)

    override suspend fun present(surface: ModularPilotSurface, revision: ModularPilotSurfaceRevision) {
        if (surface is ModularPilotSurface.Suppressed || DeviceService.isRunning.value) {
            // The legacy device service owns the notification, the widget and the tile while it runs.
            ModularPilotTile.update(ModularPilotSurface.Suppressed, null)
            return
        }
        ModularPilotTile.update(surface, revision.sessionToken)
        val widget = SettingWidget()
        if (surface is ModularPilotSurface.Inactive) {
            widget.resetStaleModularState(context)
        } else {
            widget.updateState(context, surface.toWidgetState(revision))
        }
        // The widget update can suspend across a legacy service start. Check and update the
        // notification together on the thread that runs that service's lifecycle.
        withContext(Dispatchers.Main.immediate) {
            if (!DeviceService.isRunning.value) {
                presentNotification(surface, revision)
                LdacTileService.requestUpdate(context)
            }
        }
    }

    override suspend fun resetStaleSurfaces() {
        ModularPilotTile.update(ModularPilotSurface.Inactive, null)
        SettingWidget().resetStaleModularState(context)
        LdacTileService.requestUpdate(context)
    }

    private fun presentNotification(surface: ModularPilotSurface, revision: ModularPilotSurfaceRevision) {
        val notification = notificationFor(surface, revision)
        if (notification == null) {
            notificationManager.cancel(DeviceService.NOTIFICATION_ID)
            return
        }
        ensureChannel()
        notificationManager.notify(DeviceService.NOTIFICATION_ID, notification)
    }

    private fun notificationFor(surface: ModularPilotSurface, revision: ModularPilotSurfaceRevision): Notification? {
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

            is ModularPilotSurface.Reconnecting -> surface.confirmedValueLines() + surface.failure.failureLine()

            is ModularPilotSurface.Inactive,
            is ModularPilotSurface.Suppressed,
            is ModularPilotSurface.Connecting,
            is ModularPilotSurface.Lost,
            -> emptyList()
        }
        val status = when (surface) {
            is ModularPilotSurface.Reconnecting -> context.getString(R.string.modular_pilot_status_reconnecting)

            is ModularPilotSurface.Lost -> context.getString(R.string.modular_pilot_status_failed)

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
        val sessionGeneration = revision.sessionToken?.generation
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
                    ModularPilotActionReceiver.disconnectIntent(
                        context,
                        revision.sequence,
                        sessionGeneration,
                    ),
                    PendingIntent.FLAG_IMMUTABLE,
                ),
            )
        if (surface is ModularPilotSurface.Lost) {
            builder.addAction(
                R.drawable.update_24px,
                context.getString(R.string.modular_pilot_notification_retry),
                PendingIntent.getBroadcast(
                    context,
                    ACTION_REQUEST_RETRY,
                    ModularPilotActionReceiver.retryIntent(context, revision.sequence, sessionGeneration),
                    PendingIntent.FLAG_IMMUTABLE,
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
