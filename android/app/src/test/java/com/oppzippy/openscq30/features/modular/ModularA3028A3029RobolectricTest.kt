package com.oppzippy.openscq30.features.modular

import android.app.Application
import android.app.Notification
import androidx.test.core.app.ApplicationProvider
import com.oppzippy.openscq30.lib.bindings.translateSettingId
import com.oppzippy.openscq30.lib.wrapper.Select
import com.oppzippy.openscq30.lib.wrapper.Setting
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/**
 * A6.1.1 (#466): the standard notification projection of the shared confirmed catalog.
 *
 * A 67-byte state publishes `autoPowerOff` and the notification renders its confirmed
 * value; a 60-byte state has no row, so a configured featured id is filtered out
 * instead of being shown as "disabled".
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [33], application = Application::class)
class ModularA3028A3029RobolectricTest {
    private val application: Application
        get() = ApplicationProvider.getApplicationContext()

    @Test
    fun theNotificationShowsConfirmedAutoPowerOffAndOmitsItWhenAbsent() {
        val context = application
        val revision = ModularPilotSurfaceRevision(7L, ModularSessionToken(3L), 9L)
        val autoPowerOff = ModularPilotCatalogEntry(
            settingId = "autoPowerOff",
            category = "miscellaneous",
            kind = ModularPilotSettingKind.CONTROL,
            setting = Setting.SelectSetting(
                Select(
                    listOf("disabled", "30m", "60m", "90m", "120m"),
                    listOf("Disabled", "30 minutes", "60 minutes", "90 minutes", "120 minutes"),
                ),
                "60m",
            ),
            availability = ModularPilotAvailability.Available,
        )
        for (model in listOf("A3028", "A3029")) {
            val confirmed = ModularPilotSurface.Ready(
                deviceLabel = model,
                firmware = null,
                mode = null,
                equalizerGains = null,
                ldac = null,
                ldacAvailability = null,
                writable = true,
                revision = 9L,
                catalog = listOf(autoPowerOff),
            )
            val notification = ModularDeviceNotification.build(
                context,
                confirmed,
                revision,
                ModularDeviceNotification.Content(featuredSettingIds = listOf("autoPowerOff")),
            )
            assertNotNull("$model: the confirmed catalog builds its notification", notification)
            val text = notification!!.extras.getCharSequence(Notification.EXTRA_TEXT)?.toString().orEmpty()
            assertTrue(
                "$model: the featured autoPowerOff row is rendered: $text",
                text.contains(translateSettingId("autoPowerOff")),
            )
            assertTrue("$model: the confirmed value is rendered: $text", text.contains("60 minutes"))

            val absent = confirmed.copy(catalog = emptyList())
            val absentNotification = ModularDeviceNotification.build(
                context,
                absent,
                revision,
                ModularDeviceNotification.Content(featuredSettingIds = listOf("autoPowerOff")),
            )
            assertNotNull("$model: the absent row still builds the device notification", absentNotification)
            val absentText = absentNotification!!.extras.getCharSequence(Notification.EXTRA_TEXT)?.toString().orEmpty()
            assertFalse(
                "$model: an absent autoPowerOff row is not rendered: $absentText",
                absentText.contains(translateSettingId("autoPowerOff")),
            )
            assertFalse(
                "$model: an absent autoPowerOff row is not rendered as disabled: $absentText",
                absentText.contains("Disabled"),
            )
        }
    }
}
