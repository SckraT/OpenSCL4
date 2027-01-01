package io.github.sckrat.openscl4.features.statusnotification

import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.Context
import io.github.sckrat.openscl4.R

/**
 * Channel IDs are persisted by Android for the user's settings. They are intentionally stable across package/class
 * renames: creating a different ID would lose the user's disabled channel and could re-enable an unwanted alert.
 * Only the localized display name changes. These deployed IDs remain valid even after the transition release.
 */
internal object SystemNotificationChannels {
    const val DEVICE = "com.oppzippy.openscq30.notification.DeviceServiceChannel"
    const val AUTO_CONNECT = "com.oppzippy.openscq30.notification.AutoConnectChannel"

    fun ensureDevice(context: Context, createIfMissing: Boolean = true) =
        ensure(context, DEVICE, context.getString(R.string.device_action_notification_channel), createIfMissing)

    fun ensureAutoConnect(context: Context, createIfMissing: Boolean = true) =
        ensure(context, AUTO_CONNECT, context.getString(R.string.auto_connect_notification_channel), createIfMissing)

    private fun ensure(context: Context, id: String, name: String, createIfMissing: Boolean) {
        val manager = context.getSystemService(NotificationManager::class.java) ?: return
        val existing = manager.getNotificationChannel(id)
        if (existing != null) {
            if (existing.name.toString() != name) {
                existing.name = name
                manager.createNotificationChannel(existing)
            }
            return
        }
        if (!createIfMissing) return
        val channel = NotificationChannel(id, name, NotificationManager.IMPORTANCE_LOW).apply {
            enableVibration(false)
            enableLights(false)
            setSound(null, null)
        }
        manager.createNotificationChannel(channel)
    }
}
