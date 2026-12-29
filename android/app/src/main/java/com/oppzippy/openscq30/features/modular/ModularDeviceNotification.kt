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
import com.oppzippy.openscq30.features.soundcoredevice.service.DeviceService
import com.oppzippy.openscq30.features.soundcoredevice.service.VersionedQuickPresetNotificationSlot
import com.oppzippy.openscq30.features.soundcoredevice.service.versionedQuickPresetNotificationSlots
import com.oppzippy.openscq30.lib.bindings.translateSettingId
import com.oppzippy.openscq30.lib.bindings.translateValue
import com.oppzippy.openscq30.lib.wrapper.Setting
import com.oppzippy.openscq30.lib.wrapper.toValue

/**
 * The one device notification of the shared modular surface state.
 *
 * Both the modular surface sink and the foreground `DeviceService` use this builder, so the
 * device notification has one publisher and one id. It reuses the existing device service channel and
 * notification id. Only the public model code, confirmed values and configured slot labels enter the
 * notification; no address, serial number or source name is available here.
 */
internal object ModularDeviceNotification {
    private const val ACTION_REQUEST_DISCONNECT = 1
    private const val ACTION_REQUEST_RETRY = 2
    private const val ACTION_REQUEST_QUICK_PRESET = 100

    fun ensureChannel(context: Context, createIfMissing: Boolean = true) {
        val manager = context.getSystemService(NotificationManager::class.java) ?: return
        val channelId = DeviceService.NOTIFICATION_CHANNEL_ID
        val name = context.getString(R.string.modular_pilot_notification_channel)
        val existing = manager.getNotificationChannel(channelId)
        if (existing != null) {
            if (existing.name.toString() != name) {
                existing.name = name
                manager.createNotificationChannel(existing)
            }
            return
        }
        if (!createIfMissing) return
        val channel = NotificationChannel(channelId, name, NotificationManager.IMPORTANCE_LOW).apply {
            enableVibration(false)
            enableLights(false)
            setSound(null, null)
        }
        manager.createNotificationChannel(channel)
    }

    /** Posts the device notification, or clears it when the surface has no active device notification. */
    fun post(context: Context, surface: ModularPilotSurface, revision: ModularPilotSurfaceRevision, content: Content) {
        val manager = context.getSystemService(NotificationManager::class.java) ?: return
        val notification = build(context, surface, revision, content)
        if (notification == null) {
            manager.cancel(DeviceService.NOTIFICATION_ID)
            return
        }
        ensureChannel(context)
        manager.notify(DeviceService.NOTIFICATION_ID, notification)
    }

    /** Builds the notification for [surface]; null means the shared surfaces have no device notification. */
    fun build(
        context: Context,
        surface: ModularPilotSurface,
        revision: ModularPilotSurfaceRevision,
        content: Content = Content(),
    ): Notification? {
        val label = surface.deviceLabel ?: context.getString(R.string.modular_pilot_surface_unknown_device)
        val title = when (surface) {
            is ModularPilotSurface.Inactive -> return null

            is ModularPilotSurface.Connecting ->
                context.getString(R.string.modular_pilot_notification_connecting, label)

            is ModularPilotSurface.Ready -> context.getString(R.string.modular_pilot_notification_connected, label)

            is ModularPilotSurface.Reconnecting ->
                context.getString(R.string.modular_pilot_notification_reconnecting, label)

            is ModularPilotSurface.Lost -> context.getString(R.string.modular_pilot_notification_lost, label)
        }
        val confirmedValues = when (surface) {
            is ModularPilotSurface.Ready ->
                surface.confirmedValueLines(context) + surface.featuredValueLines(context, content.featuredSettingIds)

            is ModularPilotSurface.Reconnecting ->
                surface.confirmedValueLines(context) +
                    surface.featuredValueLines(context, content.featuredSettingIds) +
                    surface.failure.failureLine(context)

            is ModularPilotSurface.Inactive,
            is ModularPilotSurface.Connecting,
            is ModularPilotSurface.Lost,
            -> emptyList()
        }
        val status = when (surface) {
            is ModularPilotSurface.Reconnecting -> context.getString(R.string.modular_pilot_status_reconnecting)

            is ModularPilotSurface.Lost -> context.getString(
                if (surface.canRetry) R.string.modular_pilot_status_failed else R.string.modular_phone_link_not_linked,
            )

            is ModularPilotSurface.Connecting -> context.getString(R.string.modular_pilot_status_connecting)

            is ModularPilotSurface.Inactive,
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
                        revision.viewRevision,
                    ),
                    PendingIntent.FLAG_IMMUTABLE,
                ),
            )
        if (surface is ModularPilotSurface.Lost && surface.canRetry) {
            builder.addAction(
                R.drawable.update_24px,
                context.getString(R.string.modular_pilot_notification_retry),
                PendingIntent.getBroadcast(
                    context,
                    ACTION_REQUEST_RETRY,
                    ModularPilotActionReceiver.retryIntent(
                        context,
                        revision.sequence,
                        sessionGeneration,
                        revision.viewRevision,
                    ),
                    PendingIntent.FLAG_IMMUTABLE,
                ),
            )
        }
        val model = surface.modelLabelForPresets()
        if (model != null && revision.sessionToken != null) {
            content.quickPresets.forEach { slot ->
                builder.addAction(
                    if (slot.slotIndex == 0) R.drawable.counter_1_24px else R.drawable.counter_2_24px,
                    slot.name,
                    PendingIntent.getBroadcast(
                        context,
                        ACTION_REQUEST_QUICK_PRESET + slot.slotIndex,
                        ModularPilotActionReceiver.quickPresetIntent(
                            context,
                            revision.sequence,
                            sessionGeneration,
                            revision.viewRevision,
                            model,
                            slot.name,
                            slot.revision,
                        ),
                        PendingIntent.FLAG_IMMUTABLE,
                    ),
                )
            }
        }
        return builder.build()
    }

    /** The configured notification slots of the model whose snapshot is displayed. */
    data class Content(
        val featuredSettingIds: List<String?> = emptyList(),
        val quickPresets: List<VersionedQuickPresetNotificationSlot> = emptyList(),
    )

    private fun ModularPilotSurface.modelLabelForPresets(): String? = when (this) {
        // Presets write only on a fresh confirmed snapshot; a recovering or read-only surface offers none.
        is ModularPilotSurface.Ready -> deviceLabel.takeIf { writable }

        else -> null
    }

    private fun ModularPilotSurface.Ready.confirmedValueLines(context: Context): List<String> = listOfNotNull(
        mode?.let {
            context.getString(R.string.modular_pilot_notification_mode, context.getString(it.summaryRes()))
        },
        ldac?.let {
            context.getString(R.string.modular_pilot_notification_ldac, toggleValueLabel(context, it))
        },
    )

    private fun ModularPilotSurface.Reconnecting.confirmedValueLines(context: Context): List<String> = listOfNotNull(
        mode?.let {
            context.getString(R.string.modular_pilot_notification_mode, context.getString(it.summaryRes()))
        },
        ldac?.let {
            context.getString(R.string.modular_pilot_notification_ldac, toggleValueLabel(context, it))
        },
    )

    /** The user's configured featured settings, read from the catalog of this same confirmed revision. */
    private fun ModularPilotSurface.featuredValueLines(context: Context, settingIds: List<String?>): List<String> {
        val catalog = when (this) {
            is ModularPilotSurface.Ready -> catalog
            is ModularPilotSurface.Reconnecting -> catalog
            else -> return emptyList()
        }
        return settingIds.filterNotNull().mapNotNull { settingId ->
            val entry = catalog.firstOrNull { it.settingId == settingId } ?: return@mapNotNull null
            val value = when (val setting = entry.setting) {
                is Setting.ActionSelectSetting -> context.getString(R.string.modular_action_current_unknown)
                is Setting.ToggleSetting -> toggleValueLabel(context, setting.value)
                else -> translateValue(setting, setting.toValue())
            }
            context.getString(
                R.string.setting_id_with_value,
                translateSettingId(settingId),
                value,
            )
        }
    }

    private fun toggleValueLabel(context: Context, enabled: Boolean): String =
        context.getString(if (enabled) R.string.modular_pilot_ldac_on else R.string.modular_pilot_ldac_off)

    private fun ModularPilotFailure.failureLine(context: Context): String = "\n" + context.getString(summaryRes())
}

/**
 * Resolves the configured notification slots of one displayed surface without touching Android state.
 *
 * A quick preset button is offered only on a fresh, writable Ready snapshot: during recovery or on a
 * read-only identity a tap would not be admitted, so the button is not drawn. Each button carries the
 * stored revision of the record it was built from. A slot naming a preset that no longer exists is
 * dropped while the remaining slots keep their original index. When the preset library cannot be read,
 * existence cannot be confirmed, so no preset button is offered.
 * Featured setting ids stay part of the content for every surface that still shows confirmed
 * values.
 */
internal fun modularNotificationContent(
    surface: ModularPilotSurface,
    featuredSettingIds: List<String?>,
    slotNames: List<String?>,
    existingPresets: Map<String, Long>?,
): ModularDeviceNotification.Content {
    val presetsAllowed = surface is ModularPilotSurface.Ready && surface.writable
    if (!presetsAllowed || existingPresets == null) {
        return ModularDeviceNotification.Content(featuredSettingIds = featuredSettingIds)
    }
    val quickPresets = versionedQuickPresetNotificationSlots(slotNames, existingPresets)
    return ModularDeviceNotification.Content(
        featuredSettingIds = featuredSettingIds,
        quickPresets = quickPresets,
    )
}
