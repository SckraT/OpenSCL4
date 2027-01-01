package io.github.sckrat.openscl4.features.statusnotification

import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.Context
import io.github.sckrat.openscl4.R

/**
 * Android stores user choices, including disabled notifications, by channel ID. Reuse an existing channel
 * on direct updates. A channel never created on this installation gets its current OpenSCL4 ID.
 */
internal object SystemNotificationChannels {
    private const val PREVIOUS_DEVICE = "com.oppzippy.openscq30.notification.DeviceServiceChannel"
    private const val PREVIOUS_AUTO_CONNECT = "com.oppzippy.openscq30.notification.AutoConnectChannel"

    fun deviceId(context: Context) = resolve(context, PREVIOUS_DEVICE, "io.github.sckrat.openscl4.notification.device")

    fun autoConnectId(context: Context) =
        resolve(context, PREVIOUS_AUTO_CONNECT, "io.github.sckrat.openscl4.notification.autoConnect")

    private fun resolve(context: Context, previous: String, current: String): String =
        context.getSystemService(NotificationManager::class.java)?.getNotificationChannel(previous)?.id ?: current

    fun ensureDevice(context: Context, createIfMissing: Boolean = true) = ensure(
        context,
        deviceId(context),
        context.getString(R.string.device_action_notification_channel),
        createIfMissing,
    )

    fun ensureAutoConnect(context: Context, createIfMissing: Boolean = true) = ensure(
        context,
        autoConnectId(context),
        context.getString(R.string.auto_connect_notification_channel),
        createIfMissing,
    )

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
