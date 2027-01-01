package io.github.sckrat.openscl4.features.modular

import android.app.Application
import android.app.Notification
import android.content.Context
import androidx.test.core.app.ApplicationProvider
import io.github.sckrat.openscl4.R
import io.github.sckrat.openscl4.lib.bindings.ModularConnection
import io.github.sckrat.openscl4.lib.bindings.ModularSessionService
import io.github.sckrat.openscl4.lib.bindings.translateSettingId
import io.github.sckrat.openscl4.lib.bindings.translateValue
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/**
 * Host-Android notification projection for the real A3951 confirmed catalog.
 *
 * The service is the same generated UniFFI binding and scripted in-memory
 * RFCOMM peer as the plain JVM test; only the notification renderer is
 * Robolectric. This proves the new sub-mode rows reach the existing device
 * notification text together with their translated values.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [33], application = Application::class)
class ModularA3951SubmodesRobolectricTest {
    @Test(timeout = 60_000)
    fun a3951SubmodeRowsRenderWithTheirConfirmedValuesInTheDeviceNotification() {
        val context: Context = ApplicationProvider.getApplicationContext()
        val service = ModularSessionService()
        val connector = A3951ScriptedConnector()
        try {
            service.openReal(a3951Target(), connector)
            val view = awaitReady(service)
            val snapshot = (view.connection as ModularConnection.Ready).snapshot
            val surface = view.toSessionView().toSurface() as DeviceSurface.Ready
            val ids = listOf("noiseCancelingMode", "transparencyMode", "customNoiseCanceling")
            val revision = DeviceSurfaceRevision(
                view.revision.toLong(),
                ModularSessionToken(view.sessionToken.toLong()),
                1L,
            )
            val notification = ModularDeviceNotification.build(
                context,
                surface,
                revision,
                ModularDeviceNotification.Content(featuredSettingIds = ids),
            )
            assertNotNull("A3951's confirmed catalog builds the device notification", notification)
            val text = notification?.extras?.getCharSequence(Notification.EXTRA_TEXT)?.toString().orEmpty()
            for (id in ids) {
                val entry = snapshot.catalog.single { it.settingId == id }
                val expected = context.getString(
                    R.string.setting_id_with_value,
                    translateSettingId(id),
                    translateValue(entry.setting, entry.setting.toValue()),
                )
                assertTrue("the A3951 notification must render $expected, got: $text", text.contains(expected))
            }
        } finally {
            runCatching { service.closeSession() }
            runCatching { service.destroy() }
        }
    }
}
