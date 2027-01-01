package io.github.sckrat.openscl4.ui.devicesettings.screens

import android.Manifest
import android.os.Build
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.sckrat.openscl4.R
import io.github.sckrat.openscl4.lib.bindings.translateSettingId
import io.github.sckrat.openscl4.ui.utils.OptionalSelect
import io.github.sckrat.openscl4.ui.utils.PermissionCheck

@Composable
fun StatusNotificationScreen(
    onNotificationPermissionGranted: () -> Unit,
    settingIds: List<String>,
    featuredSettingSlots: List<String?>,
    onFeaturedSettingSlotChange: (Int, String?) -> Unit,
    quickPresets: List<String>,
    quickPresetSlots: List<String?>,
    onQuickPresetSlotChange: (Int, String?) -> Unit,
) {
    val inner = @Composable {
        StatusNotificationInner(
            settingIds = settingIds,
            featuredSettingSlots = featuredSettingSlots,
            onFeaturedSettingSlotChange = onFeaturedSettingSlotChange,
            quickPresets = quickPresets,
            quickPresetSlots = quickPresetSlots,
            onQuickPresetSlotChange = onQuickPresetSlotChange,
        )
    }

    // Older android versions don't require any special permission for foreground service notifications
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
        PermissionCheck(
            prompt = stringResource(R.string.notification_permission_is_required),
            permission = Manifest.permission.POST_NOTIFICATIONS,
            onPermissionGranted = onNotificationPermissionGranted,
        ) {
            inner()
        }
    } else {
        inner()
    }
}

@Composable
private fun StatusNotificationInner(
    settingIds: List<String>,
    featuredSettingSlots: List<String?>,
    onFeaturedSettingSlotChange: (Int, String?) -> Unit,
    quickPresets: List<String>,
    quickPresetSlots: List<String?>,
    onQuickPresetSlotChange: (Int, String?) -> Unit,
) {
    Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(20.dp)) {
        featuredSettingSlots.forEachIndexed { index, settingId ->
            OptionalSelect(
                name = stringResource(R.string.featured_setting_x, index + 1),
                options = settingIds.map { translateSettingId(it) },
                onSelect = { onFeaturedSettingSlotChange(index, it?.let { settingIds[it] }) },
                selectedIndex = settingIds.indexOf(settingId),
            )
        }

        Spacer(Modifier.height(5.dp))

        quickPresetSlots.forEachIndexed { index, slot ->
            OptionalSelect(
                name = stringResource(R.string.quick_preset_slot_x, index + 1),
                options = quickPresets,
                onSelect = { onQuickPresetSlotChange(index, it?.let { quickPresets[it] }) },
                selectedIndex = quickPresets.indexOf(slot),
            )
        }
    }
}
