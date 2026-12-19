package com.oppzippy.openscq30.features.modular

import android.content.Context
import com.oppzippy.openscq30.features.quicksettings.LdacTileService
import com.oppzippy.openscq30.features.soundcoredevice.service.DeviceService
import com.oppzippy.openscq30.features.statusnotification.storage.FeaturedSettingSlotDao
import com.oppzippy.openscq30.features.statusnotification.storage.QuickPresetSlotDao
import com.oppzippy.openscq30.widget.SettingWidget
import com.oppzippy.openscq30.widget.toWidgetState
import dagger.hilt.android.qualifiers.ApplicationContext
import javax.inject.Inject
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withContext

/**
 * The Android sink of the shared pilot surface projection.
 *
 * It reuses the device notification channel and id, the existing settings widget and the existing LDAC
 * tile; no new user-facing surface is created. The device notification of the closed-mode foreground
 * service is built by the same [ModularDeviceNotification] builder, so the legacy notification builder
 * cannot compete with this one for the same id. While the legacy service owns the surfaces, the presenter
 * sends [ModularPilotSurface.Suppressed] and this sink leaves the notification, widget and tile to it.
 *
 * The user's configured notification slots are read for the public model code of the displayed snapshot
 * (`legacyDeviceModelKey` resolves the helper's legacy spelling): featured setting ids are rendered from
 * the shared catalog of the same revision, and quick preset buttons apply the stored preset through the
 * modular action receiver with the surface revision, session token, session revision and the stored
 * record revision read while building this surface. Only slots that still resolve to an existing preset
 * are offered.
 *
 * Each surface revision is ordered by the coordinator's monotonic sequence. Only the public model code and
 * confirmed setting values enter the projection; a widget state never carries a Bluetooth address or serial
 * number, and the fallback names are localized resources.
 */
class AndroidModularPilotSurfaceSink @Inject constructor(
    @ApplicationContext private val context: Context,
    private val featuredSettingSlotDao: FeaturedSettingSlotDao,
    private val quickPresetSlotDao: QuickPresetSlotDao,
    private val storedQuickPresets: StoredQuickPresetLibrary,
) : ModularPilotSurfaceSink {
    override suspend fun present(surface: ModularPilotSurface, revision: ModularPilotSurfaceRevision): Boolean {
        if (surface is ModularPilotSurface.Suppressed) {
            ModularPilotTile.update(surface, null)
            return true
        }
        if (DeviceService.systemSurfaceOwnership.value.held) return false
        val widget = SettingWidget()
        val widgetPublished = if (surface is ModularPilotSurface.Inactive) {
            widget.resetStaleModularState(context)
        } else {
            widget.updateState(context, surface, revision)
        }
        if (!widgetPublished) return false

        val content = notificationContent(surface)
        // Review ownership and publish without suspending on the legacy lifecycle thread.
        return withContext(Dispatchers.Main.immediate) {
            if (DeviceService.systemSurfaceOwnership.value.held) return@withContext false
            ModularPilotTile.update(surface, revision.sessionToken)
            ModularDeviceNotification.post(context, surface, revision, content)
            LdacTileService.requestUpdate(context)
            true
        }
    }

    override suspend fun resetStaleSurfaces() {
        ModularPilotTile.update(ModularPilotSurface.Inactive, null)
        SettingWidget().resetStaleModularState(context)
        LdacTileService.requestUpdate(context)
    }

    /** The configured notification slots of the displayed model, bound to this revision's catalog. */
    private suspend fun notificationContent(surface: ModularPilotSurface): ModularDeviceNotification.Content {
        val model = when (surface) {
            is ModularPilotSurface.Ready -> surface.deviceLabel
            is ModularPilotSurface.Reconnecting -> surface.deviceLabel
            else -> null
        } ?: return ModularDeviceNotification.Content()
        val slotModel = legacyDeviceModelKey(model)
        val featuredSettingIds = featuredSettingSlotDao.allSettingIds(slotModel).first()
        if (surface !is ModularPilotSurface.Ready || !surface.writable) {
            return ModularDeviceNotification.Content(featuredSettingIds = featuredSettingIds)
        }
        val slotNames = quickPresetSlotDao.allNames(slotModel).first()
        val existingPresets =
            (storedQuickPresets.identities(model) as? StoredQuickPresetIdentities.Available)
                ?.identities
                ?.associate { identity -> identity.name to identity.revision }
        return modularNotificationContent(
            surface = surface,
            featuredSettingIds = featuredSettingIds,
            slotNames = slotNames,
            existingPresets = existingPresets,
        )
    }
}
