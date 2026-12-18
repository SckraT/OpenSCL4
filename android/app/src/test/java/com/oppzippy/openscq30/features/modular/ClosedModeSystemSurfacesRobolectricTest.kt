package com.oppzippy.openscq30.features.modular

import android.Manifest
import android.app.Application
import android.app.Notification
import android.app.NotificationManager
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.Looper
import androidx.test.core.app.ApplicationProvider
import com.oppzippy.openscq30.R
import com.oppzippy.openscq30.features.autoconnect.AutoConnectService
import com.oppzippy.openscq30.features.autoconnect.handleAutoStart
import com.oppzippy.openscq30.features.autoconnect.turnOffAutoConnectWithoutNotifications
import com.oppzippy.openscq30.features.battery.SystemBatteryMode
import com.oppzippy.openscq30.features.preferences.EarbudsColor
import com.oppzippy.openscq30.features.preferences.Preferences
import com.oppzippy.openscq30.features.preferences.SoundModesView
import com.oppzippy.openscq30.features.soundcoredevice.AndroidRfcommServiceDiscovery
import com.oppzippy.openscq30.features.soundcoredevice.ModularTargetResolution
import com.oppzippy.openscq30.features.soundcoredevice.ModularTargetResolver
import com.oppzippy.openscq30.features.soundcoredevice.RfcommServiceDiscovery
import com.oppzippy.openscq30.features.soundcoredevice.service.DeviceService
import com.oppzippy.openscq30.features.whatsnew.WhatsNewStore
import com.oppzippy.openscq30.lib.bindings.ModularIoStage
import com.oppzippy.openscq30.lib.bindings.ModularSessionFailure
import com.oppzippy.openscq30.lib.bindings.ModularTransportFailure
import com.oppzippy.openscq30.lib.bindings.translateSettingId
import com.oppzippy.openscq30.lib.wrapper.PairedDevice
import com.oppzippy.openscq30.lib.wrapper.Select
import com.oppzippy.openscq30.lib.wrapper.Setting
import com.oppzippy.openscq30.ui.theme.ThemeType
import com.oppzippy.openscq30.widget.WidgetSetting
import com.oppzippy.openscq30.widget.modularWidgetRows
import com.oppzippy.openscq30.widget.toWidgetState
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/**
 * Host-JVM Android checks for the closed-mode system surfaces (#430): the real notification builder
 * and channel, the notification-permission gate of boot/update starts and the BLUETOOTH_CONNECT
 * refusal of a real RFCOMM target. It deliberately runs without Hilt and without the UniFFI library.
 */
@RunWith(RobolectricTestRunner::class)
// A plain Application avoids OpenSCQ30Application's native library load in the Robolectric sandbox;
// these checks need neither Hilt nor UniFFI.
@Config(sdk = [33], application = Application::class)
class ClosedModeSystemSurfacesRobolectricTest {
    private val application: Application
        get() = ApplicationProvider.getApplicationContext()

    private val context: Context
        get() = application

    @Before
    fun resetPreferences() {
        Preferences(application).autoConnect = false
        shadowOf(application).clearStartedServices()
    }

    @Test
    fun surfaceDisconnectReachesTheRuntimeReceiverOfABoundService() {
        var deliveries = 0
        val receiver = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                assertEquals(application.packageName, intent.`package`)
                // Robolectric can also route a component-targeted broadcast by action.
                // Android only resolves runtime receivers when the component is absent.
                assertEquals(null, intent.component)
                deliveries++
            }
        }
        application.registerReceiver(
            receiver,
            IntentFilter(DeviceService.ACTION_DISCONNECT),
            Context.RECEIVER_NOT_EXPORTED,
        )
        try {
            ModularPilotActionReceiver().stopClosedModeService(application)
            shadowOf(Looper.getMainLooper()).idle()
            assertEquals(1, deliveries)
        } finally {
            application.unregisterReceiver(receiver)
        }
    }

    @Test
    fun theClosedModeNotificationBuildsOnTheDeviceChannelFromTheSharedSurface() {
        val surface = readySurface()
        val revision = ModularPilotSurfaceRevision(7L, ModularSessionToken(3L), 9L)

        ModularDeviceNotification.post(context, surface, revision, ModularDeviceNotification.Content())

        val manager = context.getSystemService(NotificationManager::class.java)
        val notification = shadowOf(manager).getNotification(DeviceService.NOTIFICATION_ID)
        assertNotNull("the shared device notification id is posted", notification)
        assertEquals(DeviceService.NOTIFICATION_CHANNEL_ID, notification?.channelId)
        assertEquals(
            context.getString(R.string.modular_pilot_notification_connected, "A3954"),
            notification?.extras?.getCharSequence(Notification.EXTRA_TITLE)?.toString(),
        )
        val text = notification?.extras?.getCharSequence(Notification.EXTRA_TEXT)?.toString().orEmpty()
        assertTrue(text.contains("Mode:"))
        assertTrue(text.contains("LDAC:"))
        assertEquals(
            context.getString(R.string.modular_pilot_notification_channel),
            manager.getNotificationChannel(DeviceService.NOTIFICATION_CHANNEL_ID)?.name,
        )
        assertEquals("one device notification entry", 1, shadowOf(manager).allNotifications.size)

        assertNull(
            "an inactive surface has no device notification",
            ModularDeviceNotification.build(context, ModularPilotSurface.Inactive, revision),
        )
        assertNull(
            "a suppressed surface leaves the legacy notification alone",
            ModularDeviceNotification.build(context, ModularPilotSurface.Suppressed, revision),
        )

        ModularDeviceNotification.post(
            context,
            ModularPilotSurface.Inactive,
            revision,
            ModularDeviceNotification.Content(),
        )
        assertNull(
            "the inactive post clears the device notification",
            shadowOf(manager).getNotification(DeviceService.NOTIFICATION_ID),
        )
    }

    @Test
    fun all_forty_confirmed_model_catalogs_build_their_own_device_notification() {
        val surfaces = loadParitySurfaces()
        assertEquals(40, surfaces.size)
        val revision = ModularPilotSurfaceRevision(11L, ModularSessionToken(4L), 7L)

        for ((model, surface) in surfaces) {
            val info = surface.catalog.first {
                it.kind == ModularPilotSettingKind.INFORMATION && it.setting is Setting.InformationSetting
            }
            val setting = info.setting as Setting.InformationSetting
            val notification = ModularDeviceNotification.build(
                context,
                surface,
                revision,
                ModularDeviceNotification.Content(featuredSettingIds = listOf(info.settingId)),
            )
            assertNotNull("$model: the confirmed catalog builds a device notification", notification)
            val title = notification?.extras?.getCharSequence(Notification.EXTRA_TITLE)?.toString().orEmpty()
            assertTrue("$model: the title carries the model label: $title", title.contains(model))
            val text = notification?.extras?.getCharSequence(Notification.EXTRA_TEXT)?.toString().orEmpty()
            assertTrue(
                "$model: notification must render its own ${info.settingId} row, got: $text",
                text.contains(setting.value) || text.contains(setting.translatedValue),
            )
        }
    }

    @Test
    fun a3909NotificationShowsOnlyReportedBatteryRowsThroughTheSharedCatalog() {
        val (present, captured) = a3909Surfaces()
        val revision = ModularPilotSurfaceRevision(14L, ModularSessionToken(6L), 11L)
        val featuredIds = listOf("batteryLevelLeft", "batteryLevelRight", "batteryLevel")
        val leftLine = context.getString(
            R.string.setting_id_with_value,
            translateSettingId("batteryLevelLeft"),
            "20%",
        )
        val rightLine = context.getString(
            R.string.setting_id_with_value,
            translateSettingId("batteryLevelRight"),
            "80%",
        )

        val presentNotification = ModularDeviceNotification.build(
            context,
            present,
            revision,
            ModularDeviceNotification.Content(featuredSettingIds = featuredIds),
        )
        val presentText = presentNotification?.extras
            ?.getCharSequence(Notification.EXTRA_TEXT)?.toString().orEmpty()
        assertEquals(
            "a reported A3909 left and right battery render as two featured lines",
            listOf(leftLine, rightLine),
            presentText.lines(),
        )
        assertTrue(
            "the reconstructed variant never renders a battery line as 0%",
            presentText.lines().none { it.substringAfterLast(": ").trim() == "0%" },
        )

        val rightOnlyLine = context.getString(
            R.string.setting_id_with_value,
            translateSettingId("batteryLevelRight"),
            "100%",
        )
        val capturedNotification = ModularDeviceNotification.build(
            context,
            captured,
            revision,
            ModularDeviceNotification.Content(featuredSettingIds = featuredIds),
        )
        val capturedText = capturedNotification?.extras
            ?.getCharSequence(Notification.EXTRA_TEXT)?.toString().orEmpty()
        assertEquals(
            "the captured A3909 state with the 0xFF left marker renders only the right battery",
            listOf(rightOnlyLine),
            capturedText.lines(),
        )
        assertFalse(
            "the captured state never invents a left battery row",
            capturedText.contains(translateSettingId("batteryLevelLeft")),
        )
        assertTrue(
            "the absent left battery never renders as 0% and no extra configured id adds a line",
            capturedText.lines().none { it.substringAfterLast(": ").trim() == "0%" },
        )
    }

    @Test
    fun a3909WidgetShowsOnlyReportedBatteryRowsThroughTheSharedCatalog() {
        val (present, captured) = a3909Surfaces()
        val selectedIds = listOf("batteryLevelLeft", "batteryLevelRight", "batteryLevel", "twsStatus")
        val tws = WidgetSetting.Information(
            "twsStatus",
            Setting.InformationSetting("Disconnected", "Disconnected"),
        )
        assertEquals(
            "a reported left and right battery render as information rows beside the TWS row",
            listOf(
                WidgetSetting.Information(
                    "batteryLevelLeft",
                    Setting.InformationSetting("20%", "20%"),
                ),
                WidgetSetting.Information(
                    "batteryLevelRight",
                    Setting.InformationSetting("80%", "80%"),
                ),
                tws,
            ),
            modularWidgetRows(selectedIds, present),
        )
        val capturedRows = modularWidgetRows(selectedIds, captured)
        assertEquals(
            "the captured 0xFF left marker leaves only the reported right battery in the widget",
            listOf(
                WidgetSetting.Information(
                    "batteryLevelRight",
                    Setting.InformationSetting("100%", "100%"),
                ),
                tws,
            ),
            capturedRows,
        )
        assertTrue(
            "an absent left battery is never rendered as a 0% widget row",
            capturedRows.none { row ->
                row is WidgetSetting.Information &&
                    row.settingId.startsWith("batteryLevel") &&
                    (row.setting as Setting.InformationSetting).value == "0%"
            },
        )
    }

    @Test
    fun a3931AndA3935GestureRowsRenderInTheNotificationOnlyWhenTheCatalogPublishesThem() {
        val revision = ModularPilotSurfaceRevision(13L, ModularSessionToken(5L), 9L)
        val ids = listOf(
            "leftDoublePress",
            "leftLongPress",
            "rightDoublePress",
            "rightLongPress",
            "leftSinglePress",
            "rightSinglePress",
        )
        val initialValues = listOf(
            "VolumeDown",
            "PreviousSong",
            "NextSong",
            "AmbientSoundMode",
            "VoiceAssistant",
            "PreviousSong",
        )
        val options = listOf(
            "VolumeUp",
            "VolumeDown",
            "PreviousSong",
            "NextSong",
            "AmbientSoundMode",
            "VoiceAssistant",
            "PlayPause",
        )
        val states = listOf(
            "enabled" to listOf(1, 1, 1, 1, 1, 1),
            "mixed" to listOf(1, 0, 1, 0, 1, 0),
            "disabled" to listOf(0, 0, 0, 0, 0, 0),
        )
        for (model in listOf("A3931", "A3935")) {
            for ((variant, flags) in states) {
                val catalog = buildList {
                    add(
                        ModularPilotCatalogEntry(
                            settingId = "twsStatus",
                            category = "miscellaneous",
                            kind = ModularPilotSettingKind.INFORMATION,
                            setting = Setting.InformationSetting("Connected", "Connected"),
                            availability = ModularPilotAvailability.Available,
                        ),
                    )
                    for (index in ids.indices) {
                        if (flags[index] == 1) {
                            add(
                                ModularPilotCatalogEntry(
                                    settingId = ids[index],
                                    category = "buttonConfiguration",
                                    kind = ModularPilotSettingKind.CONTROL,
                                    setting = Setting.OptionalSelectSetting(
                                        Select(options, options),
                                        initialValues[index],
                                    ),
                                    availability = ModularPilotAvailability.Available,
                                ),
                            )
                        }
                    }
                }
                val surface = ModularPilotSurface.Ready(
                    deviceLabel = model,
                    firmware = "00.00",
                    mode = null,
                    equalizerGains = null,
                    ldac = null,
                    ldacAvailability = null,
                    writable = true,
                    revision = 9L,
                    catalog = catalog,
                )
                val notification = ModularDeviceNotification.build(
                    context,
                    surface,
                    revision,
                    ModularDeviceNotification.Content(featuredSettingIds = ids),
                )
                assertNotNull("$model/$variant builds a device notification", notification)
                val text = notification!!.extras?.getCharSequence(Notification.EXTRA_TEXT)?.toString().orEmpty()
                for (index in ids.indices) {
                    val label = translateSettingId(ids[index])
                    if (flags[index] == 1) {
                        assertTrue(
                            "$model/$variant notification renders enabled ${ids[index]} ($label), got: $text",
                            text.contains(label),
                        )
                    } else {
                        assertFalse(
                            "$model/$variant notification omits hidden ${ids[index]} ($label), got: $text",
                            text.contains(label),
                        )
                    }
                }
                val widgetRows = modularWidgetRows(ids, surface)
                val expectedIds = ids.filterIndexed { index, _ -> flags[index] == 1 }
                val widgetIds = widgetRows.map { row ->
                    when (row) {
                        is WidgetSetting.Information -> row.settingId
                        is WidgetSetting.Editable -> row.settingId
                        is WidgetSetting.ReadOnly -> row.settingId
                        is WidgetSetting.Blocked -> row.settingId
                    }
                }
                assertEquals("$model/$variant widget rows", expectedIds, widgetIds)
                assertTrue(
                    "$model/$variant widget rows stay editable controls",
                    widgetRows.all { it is WidgetSetting.Editable },
                )
            }
        }
    }

    @Test
    fun theA3955ImmersiveActionNeverShowsAChosenModeAsConfirmedOnSystemSurfaces() {
        val choices = Select(
            options = listOf("Disabled", "GamingMode", "MovieMode"),
            localizedOptions = listOf("Disabled", "Gaming mode", "Movie mode"),
        )
        val catalog = listOf(
            ModularPilotCatalogEntry(
                settingId = "immersiveExperience",
                category = "miscellaneous",
                kind = ModularPilotSettingKind.ACTION,
                setting = Setting.ActionSelectSetting(choices),
                availability = ModularPilotAvailability.Available,
            ),
        )
        val surface = ModularPilotSurface.Ready(
            deviceLabel = "A3955",
            firmware = "01.61",
            mode = null,
            equalizerGains = null,
            ldac = null,
            ldacAvailability = null,
            writable = true,
            revision = 11L,
            catalog = catalog,
        )
        val revision = ModularPilotSurfaceRevision(3L, ModularSessionToken(9L), 11L)
        val unknown = context.getString(R.string.modular_action_current_unknown)
        val notification = ModularDeviceNotification.build(
            context,
            surface,
            revision,
            ModularDeviceNotification.Content(featuredSettingIds = listOf("immersiveExperience")),
        )
        assertNotNull("the notification builds from the shared catalog", notification)
        val text = notification?.extras?.getCharSequence(Notification.EXTRA_TEXT)?.toString().orEmpty()
        assertTrue(
            "a featured unknown action renders the explicit unknown label, not a mode: $text",
            text.contains(
                context.getString(
                    R.string.setting_id_with_value,
                    translateSettingId("immersiveExperience"),
                    unknown,
                ),
            ),
        )
        for (choiceLabel in listOf("Disabled", "Gaming mode", "Movie mode")) {
            assertFalse(
                "notification must not present the action choice '$choiceLabel' as read: $text",
                text.contains(choiceLabel),
            )
        }

        val rows = modularWidgetRows(listOf("immersiveExperience"), surface)
        val row = rows.single()
        assertTrue("the widget offers the action as a control", row is WidgetSetting.Editable)
        assertTrue((row as WidgetSetting.Editable).setting is Setting.ActionSelectSetting)
        val rendered = surface.toWidgetState(revision, rows)
        val json = Json.encodeToString<com.oppzippy.openscq30.widget.SettingWidgetState>(rendered)
        assertTrue("the widget state carries the typed action row", json.contains("\"actionSelect\""))
        assertFalse("the widget state never contains a chosen current mode", json.contains("\"value\""))
        // The surface exposes only action choices, so re-reading after any ACK still has
        // no chosen mode; the notification text above is built from the same empty-value row.
        assertTrue(unknown.isNotBlank())
        val russian = context.createConfigurationContext(
            android.content.res.Configuration(context.resources.configuration).apply {
                setLocale(java.util.Locale("ru"))
            },
        )
        assertEquals(
            "new strings follow the Android localization rule",
            "Текущее значение неизвестно",
            russian.getString(R.string.modular_action_current_unknown),
        )
    }

    @Test
    fun theAmbiguousAcknowledgementMessageSaysNotSentAndDirectsReconnect() {
        val english = context.getString(R.string.modular_pilot_write_acknowledgement_ambiguous)
        assertTrue(
            "the refusal must say the command was not sent: $english",
            english.startsWith("Not sent:"),
        )
        assertTrue(
            "the refusal must direct the user to reconnect: $english",
            english.contains("Reconnect", ignoreCase = true),
        )
        assertFalse(
            "the refusal must not reuse the generic unconfirmed-write text: $english",
            english.contains("could not be confirmed", ignoreCase = true),
        )
        assertFalse(
            "the refusal must not offer a meaningless retry: $english",
            english.contains("retry", ignoreCase = true) || english.contains("try again", ignoreCase = true),
        )
        val russian = context.createConfigurationContext(
            android.content.res.Configuration(context.resources.configuration).apply {
                setLocale(java.util.Locale("ru"))
            },
        ).getString(R.string.modular_pilot_write_acknowledgement_ambiguous)
        assertTrue("the Russian message says it was not sent: $russian", russian.startsWith("Не отправлено:"))
        assertTrue(
            "the Russian message directs reconnect: $russian",
            russian.contains("Переподключитесь"),
        )
    }

    @Test
    fun theNotificationPermissionGateAppliesToBootAndPackageReplacedStarts() {
        val preferences = Preferences(application)
        preferences.autoConnect = true
        shadowOf(application).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)

        handleAutoStart(application, Intent.ACTION_BOOT_COMPLETED, preferences)
        assertEquals(
            AutoConnectService::class.java.name,
            shadowOf(application).nextStartedService?.component?.className,
        )

        shadowOf(application).clearStartedServices()
        handleAutoStart(application, Intent.ACTION_MY_PACKAGE_REPLACED, preferences)
        assertEquals(
            AutoConnectService::class.java.name,
            shadowOf(application).nextStartedService?.component?.className,
        )
    }

    @Test
    fun noBootOrUpdateStartWithoutNotificationPermissionOrAutoconnect() {
        val preferences = Preferences(application)
        preferences.autoConnect = true
        shadowOf(application).denyPermissions(Manifest.permission.POST_NOTIFICATIONS)

        handleAutoStart(application, Intent.ACTION_BOOT_COMPLETED, preferences)
        assertNull(
            "boot must not start the foreground service without POST_NOTIFICATIONS",
            shadowOf(application).nextStartedService,
        )
        shadowOf(application).clearStartedServices()
        handleAutoStart(application, Intent.ACTION_MY_PACKAGE_REPLACED, preferences)
        assertNull(
            "update must not start the foreground service without POST_NOTIFICATIONS",
            shadowOf(application).nextStartedService,
        )
        assertTrue("the boot receiver itself must not silently flip the preference", preferences.autoConnect)

        preferences.autoConnect = false
        shadowOf(application).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        shadowOf(application).clearStartedServices()
        handleAutoStart(application, Intent.ACTION_BOOT_COMPLETED, preferences)
        assertNull("disabled autoconnect does not start the service", shadowOf(application).nextStartedService)

        preferences.autoConnect = true
        shadowOf(application).clearStartedServices()
        handleAutoStart(application, Intent.ACTION_PACKAGE_REPLACED, preferences)
        assertNull("an unrelated action is ignored", shadowOf(application).nextStartedService)
    }

    @Test
    fun turningOffAutoconnectWithoutNotificationPermissionIsTheForegroundRecovery() {
        val preferences = Preferences(application)
        preferences.autoConnect = true
        shadowOf(application).denyPermissions(Manifest.permission.POST_NOTIFICATIONS)

        assertTrue(turnOffAutoConnectWithoutNotifications(application, preferences, sdkInt = 33))
        assertFalse(preferences.autoConnect)
    }

    @Test
    fun missingBluetoothConnectPermissionRefusesARealTargetWithoutSimulatorFallback() {
        val address = "AA:BB:CC:DD:EE:FF"
        shadowOf(application).denyPermissions(Manifest.permission.BLUETOOTH_CONNECT)
        val discovery = AndroidRfcommServiceDiscovery(application, sdkInt = 33)

        assertEquals(RfcommServiceDiscovery.PermissionDenied, runBlocking { discovery.serviceUuids(address) })

        val resolver = ModularTargetResolver(
            savedDevices = { listOf(PairedDevice(address, "SoundcoreA3954", false)) },
            discovery = discovery,
        )
        val resolution = runBlocking { resolver.resolve(address) }
        assertEquals(
            ModularTargetResolution.Failed(
                ModularSessionFailure.Transport(
                    stage = ModularIoStage.CONNECT,
                    failure = ModularTransportFailure.ACCESS_DENIED,
                ),
            ),
            resolution,
        )
    }

    @Test
    fun preferencesAndWhatsNewKeepTheirKeysAndValuesAcrossReloadedStores() {
        val preferences = Preferences(context)
        preferences.autoConnect = true
        preferences.modularSession = true
        preferences.theme = ThemeType.Dark
        preferences.dynamicColor = true
        preferences.earbudsColor = EarbudsColor.Black
        preferences.lastDeviceMacAddress = "00:00:00:00:00:01"
        preferences.soundModesView = SoundModesView.Scale
        preferences.showOneEarbudBadge = false
        preferences.systemBatteryMode = SystemBatteryMode.Always

        val whatsNew = WhatsNewStore(context)
        whatsNew.setVersion2BreakingChangesMessageShown(true)

        val reloaded = Preferences(context)
        assertTrue(reloaded.autoConnect)
        assertTrue(reloaded.modularSession)
        assertEquals(ThemeType.Dark, reloaded.theme)
        assertTrue(reloaded.dynamicColor)
        assertEquals(EarbudsColor.Black, reloaded.earbudsColor)
        assertEquals("00:00:00:00:00:01", reloaded.lastDeviceMacAddress)
        assertEquals(SoundModesView.Scale, reloaded.soundModesView)
        assertFalse(reloaded.showOneEarbudBadge)
        assertEquals(SystemBatteryMode.Always, reloaded.systemBatteryMode)
        assertTrue(WhatsNewStore(context).version2BreakingChangesMessageShown.value)

        val raw = context.getSharedPreferences("preferences", Context.MODE_PRIVATE)
        assertEquals(
            setOf(
                "autoConnect",
                "modularSession",
                "theme",
                "dynamicColor",
                "earbudsColor",
                "lastDeviceMacAddress",
                "soundModesView",
                "showOneEarbudBadge",
                "systemBatteryMode",
            ),
            raw.all.keys,
        )
        assertEquals(
            "the whats-new flag keeps its existing store and key",
            true,
            context.getSharedPreferences("whats-new", Context.MODE_PRIVATE)
                .getBoolean("version2BreakingChangesMessageShown", false),
        )
    }

    private fun readySurface(): ModularPilotSurface.Ready = ModularPilotSurface.Ready(
        deviceLabel = "A3954",
        firmware = "04.29",
        mode = ModularPilotMode.NOISE_CANCELING,
        equalizerGains = List(10) { 0 },
        ldac = true,
        ldacAvailability = ModularPilotAvailability.Available,
        writable = true,
        revision = 9L,
    )

    /**
     * The A3909 catalog shape from the 40-model fixture plus one reconstructed present-left
     * variant. The two reported percentages ("20%" and "80%") are literal legacy
     * `dual_battery(5)` expectations for raw steps 1 and 4, not derived from a mock.
     */
    private fun a3909Surfaces(): Pair<ModularPilotSurface.Ready, ModularPilotSurface.Ready> {
        val captured = loadParitySurfaces().getValue("A3909")
        val entries = captured.catalog.toMutableList()
        val rightIndex = entries.indexOfFirst { it.settingId == "batteryLevelRight" }
        assertTrue("the A3909 fixture carries its right battery row", rightIndex >= 0)
        entries[rightIndex] = entries[rightIndex].copy(
            setting = Setting.InformationSetting("80%", "80%"),
        )
        entries.add(
            rightIndex,
            ModularPilotCatalogEntry(
                settingId = "batteryLevelLeft",
                category = "deviceInformation",
                kind = ModularPilotSettingKind.INFORMATION,
                setting = Setting.InformationSetting("20%", "20%"),
                availability = ModularPilotAvailability.Available,
            ),
        )
        return captured.copy(catalog = entries) to captured
    }
}
