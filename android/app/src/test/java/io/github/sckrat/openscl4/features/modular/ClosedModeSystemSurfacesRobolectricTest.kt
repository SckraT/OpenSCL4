package io.github.sckrat.openscl4.features.modular

import android.Manifest
import android.app.Application
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.Uri
import android.os.Looper
import android.os.Parcel
import androidx.test.core.app.ApplicationProvider
import androidx.work.ListenableWorker
import androidx.work.WorkerParameters
import androidx.work.workDataOf
import io.github.sckrat.openscl4.Native
import io.github.sckrat.openscl4.R
import io.github.sckrat.openscl4.features.autoconnect.AutoConnectCoordinator
import io.github.sckrat.openscl4.features.autoconnect.AutoConnectService
import io.github.sckrat.openscl4.features.autoconnect.handleAutoStart
import io.github.sckrat.openscl4.features.autoconnect.turnOffAutoConnectWithoutNotifications
import io.github.sckrat.openscl4.features.battery.SystemBatteryMode
import io.github.sckrat.openscl4.features.preferences.EarbudsColor
import io.github.sckrat.openscl4.features.preferences.Preferences
import io.github.sckrat.openscl4.features.preferences.SoundModesView
import io.github.sckrat.openscl4.features.soundcoredevice.AndroidRfcommServiceDiscovery
import io.github.sckrat.openscl4.features.soundcoredevice.ModularTargetResolution
import io.github.sckrat.openscl4.features.soundcoredevice.ModularTargetResolver
import io.github.sckrat.openscl4.features.soundcoredevice.RfcommServiceDiscovery
import io.github.sckrat.openscl4.features.soundcoredevice.service.DeviceService
import io.github.sckrat.openscl4.features.soundcoredevice.service.DeviceServiceConnections
import io.github.sckrat.openscl4.features.soundcoredevice.service.VersionedQuickPresetNotificationSlot
import io.github.sckrat.openscl4.features.statusnotification.SystemNotificationChannels
import io.github.sckrat.openscl4.features.whatsnew.WhatsNewStore
import io.github.sckrat.openscl4.lib.bindings.LanguageIdentifier
import io.github.sckrat.openscl4.lib.bindings.ModularIoStage
import io.github.sckrat.openscl4.lib.bindings.ModularSessionFailure
import io.github.sckrat.openscl4.lib.bindings.ModularTransportFailure
import io.github.sckrat.openscl4.lib.bindings.translateSettingId
import io.github.sckrat.openscl4.lib.wrapper.PairedDevice
import io.github.sckrat.openscl4.lib.wrapper.Select
import io.github.sckrat.openscl4.lib.wrapper.Setting
import io.github.sckrat.openscl4.lib.wrapper.Value
import io.github.sckrat.openscl4.ui.theme.ThemeType
import io.github.sckrat.openscl4.widget.InitializePinnedSettingWidget
import io.github.sckrat.openscl4.widget.SettingWidgetWorkerFactory
import io.github.sckrat.openscl4.widget.WidgetSetting
import io.github.sckrat.openscl4.widget.modularWidgetRows
import io.github.sckrat.openscl4.widget.toWidgetState
import io.mockk.every
import io.mockk.mockk
import io.mockk.verify
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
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
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/**
 * Host-JVM Android checks for the closed-mode system surfaces (#430): the real notification builder
 * and channel, the notification-permission gate of boot/update starts and the BLUETOOTH_CONNECT
 * refusal of a real RFCOMM target. It deliberately runs without Hilt and without the UniFFI library.
 */
@RunWith(RobolectricTestRunner::class)
// A plain Application avoids OpenSCL4Application's native library load in the Robolectric sandbox;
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
                assertEquals(11L, intent.getLongExtra(DeviceService.INTENT_EXTRA_CLOSED_SEQUENCE, 0L))
                assertEquals(12L, intent.getLongExtra(DeviceService.INTENT_EXTRA_MODULAR_SELECTION, 0L))
                deliveries++
            }
        }
        application.registerReceiver(
            receiver,
            IntentFilter(DeviceService.ACTION_MODULAR_SURFACE_DISCONNECT),
            Context.RECEIVER_NOT_EXPORTED,
        )
        try {
            DeviceActionReceiver().stopClosedModeService(
                application,
                closedSequence = 11L,
                serviceSelection = 12L,
            )
            shadowOf(Looper.getMainLooper()).idle()
            assertEquals(1, deliveries)
        } finally {
            application.unregisterReceiver(receiver)
        }
    }

    @Test
    fun theClosedModeNotificationBuildsOnTheDeviceChannelFromTheSharedSurface() {
        val surface = readySurface()
        val revision = DeviceSurfaceRevision(7L, ModularSessionToken(3L), 9L)

        ModularDeviceNotification.post(context, surface, revision, ModularDeviceNotification.Content())

        val manager = context.getSystemService(NotificationManager::class.java)
        val notification = shadowOf(manager).getNotification(DeviceService.NOTIFICATION_ID)
        assertNotNull("the shared device notification id is posted", notification)
        assertEquals(SystemNotificationChannels.deviceId(context), notification?.channelId)
        assertEquals(
            context.getString(R.string.device_action_notification_connected, "A3954"),
            notification?.extras?.getCharSequence(Notification.EXTRA_TITLE)?.toString(),
        )
        val text = notification?.extras?.getCharSequence(Notification.EXTRA_TEXT)?.toString().orEmpty()
        assertTrue(text.contains("Mode:"))
        assertTrue(text.contains("LDAC:"))
        assertEquals(
            context.getString(R.string.device_action_notification_channel),
            manager.getNotificationChannel(SystemNotificationChannels.deviceId(context))?.name,
        )
        assertEquals("one device notification entry", 1, shadowOf(manager).allNotifications.size)

        assertNull(
            "an inactive surface has no device notification",
            ModularDeviceNotification.build(context, DeviceSurface.Inactive, revision),
        )

        ModularDeviceNotification.post(
            context,
            DeviceSurface.Inactive,
            revision,
            ModularDeviceNotification.Content(),
        )
        assertNull(
            "the inactive post clears the device notification",
            shadowOf(manager).getNotification(DeviceService.NOTIFICATION_ID),
        )
    }

    @Test
    @Config(qualifiers = "ru")
    fun theAppLanguageLocalizesReadyModeValuesLdacAndDisconnect() {
        val modes = mapOf(
            SessionMode.NORMAL to "Обычный",
            SessionMode.NOISE_CANCELING to "Шумоподавление",
            SessionMode.TRANSPARENCY to "Прозрачность",
            SessionMode.AIRPLANE_MODE to "Режим полёта",
        )

        for ((mode, label) in modes) {
            assertNotification(
                localizedReadySurface().copy(mode = mode),
                "Подключено: A3954",
                "Режим: $label\nLDAC: Включено",
                "Отключить",
                "Preset 1",
            )
        }
        assertNotification(
            localizedReadySurface().copy(writable = false, ldac = false),
            "Подключено: A3954",
            "Режим: Обычный\nLDAC: Выключено",
            "Отключить",
        )
    }

    @Test
    @Config(qualifiers = "ru")
    fun aRussianConnectionKeepsLocalizedTextAndActionsThroughRecoveryAndLoss() {
        val lost = DeviceSurface.Lost("A3954", SessionFailure.Closed)
        assertNotification(
            DeviceSurface.Connecting("A3954"),
            "Подключение: A3954",
            "Подключение…",
            "Отключить",
        )
        assertNotification(
            DeviceSurface.Reconnecting(
                deviceLabel = "A3954",
                firmware = null,
                mode = SessionMode.NORMAL,
                equalizerGains = null,
                ldac = true,
                failure = SessionFailure.Closed,
            ),
            "Переподключение: A3954",
            "Режим: Обычный\nLDAC: Включено\n\nСессия неожиданно закрылась\nПереподключение…",
            "Отключить",
        )
        assertNotification(
            lost.copy(canRetry = false),
            "A3954 отключено",
            "Наушники не подключены к этому телефону по Bluetooth. Управление недоступно до восстановления связи.",
            "Отключить",
        )
        assertNotification(lost, "A3954 отключено", "Сессия завершилась с ошибкой", "Отключить", "Повторить")
        assertNotification(
            localizedReadySurface(),
            "Подключено: A3954",
            "Режим: Обычный\nLDAC: Включено",
            "Отключить",
            "Preset 1",
        )

        val manager = context.getSystemService(NotificationManager::class.java)
        ModularDeviceNotification.post(
            context,
            DeviceSurface.Inactive,
            DeviceSurfaceRevision(7L, ModularSessionToken(3L), 9L),
            ModularDeviceNotification.Content(),
        )
        assertNull(shadowOf(manager).getNotification(DeviceService.NOTIFICATION_ID))
    }

    @Test
    @Config(qualifiers = "en")
    fun englishReadyAndLostNotificationsKeepTheirTextAndActions() {
        assertNotification(
            localizedReadySurface(),
            "Connected to A3954",
            "Mode: Normal\nLDAC: On",
            "Disconnect",
            "Preset 1",
        )
        assertNotification(
            DeviceSurface.Lost("A3954", SessionFailure.Closed),
            "A3954 is disconnected",
            "Session failed",
            "Disconnect",
            "Retry",
        )
    }

    @Test
    @Config(qualifiers = "es")
    fun anUntranslatedNotificationUsesEnglishFallback() {
        assertNotification(
            localizedReadySurface(),
            "Connected to A3954",
            "Mode: Normal\nLDAC: On",
            "Disconnect",
            "Preset 1",
        )
    }

    @Test
    fun aFeaturedToggleShowsLocalizedOnAndOffValues() {
        val revision = DeviceSurfaceRevision(7L, ModularSessionToken(3L), 9L)
        val content = ModularDeviceNotification.Content(featuredSettingIds = listOf("ldac"))
        val cases = listOf(
            Triple("ru", true, "LDAC: Включено"),
            Triple("ru", false, "LDAC: Выключено"),
            Triple("en", true, "LDAC: On"),
            Triple("en", false, "LDAC: Off"),
            Triple("es", true, "LDAC: On"),
        )
        for ((language, enabled, expected) in cases) {
            RuntimeEnvironment.setQualifiers(language)
            val entry = SessionCatalogEntry(
                settingId = "ldac",
                category = "soundMode",
                kind = SessionSettingKind.CONTROL,
                setting = Setting.ToggleSetting(enabled),
                availability = SessionAvailability.Available,
            )
            val surface = localizedReadySurface().copy(mode = null, ldac = null, catalog = listOf(entry))
            val notification = ModularDeviceNotification.build(context, surface, revision, content)
            assertEquals(expected, notification?.extras?.getCharSequence(Notification.EXTRA_TEXT)?.toString())
        }
    }

    @Test
    fun featuredValuesFollowTheAppLanguageWithoutANewSnapshot() {
        val surface = featuredSurface(
            "ambientSoundMode" to Setting.SelectSetting(Select(listOf("Normal"), listOf("Normal")), "Normal"),
            "twsStatus" to Setting.InformationSetting("Connected", "Connected"),
            "easyChatWaitTime" to Setting.SelectSetting(Select(listOf("10s"), listOf("10 seconds")), "10s"),
            "limitHighVolumeRefreshRate" to
                Setting.SelectSetting(Select(listOf("10s"), listOf("Every 10 seconds")), "10s"),
        )
        val russianSurface = featuredSurface(
            "ambientSoundMode" to Setting.SelectSetting(
                Select(listOf("NoiseCanceling"), listOf("Шумоподавление")),
                "NoiseCanceling",
            ),
            "autoPowerOff" to Setting.SelectSetting(Select(listOf("TenMinutes"), listOf("10 минут")), "TenMinutes"),
            "customEqualizerProfile" to Setting.ModifiableSelectSetting(
                Select(listOf("Обычный"), listOf("Обычный")),
                "Обычный",
            ),
        )
        val english = listOf("Normal", "Connected", "10 seconds", "Every 10 seconds")
        val russian = listOf("Обычный", "Подключено", "10 секунд", "Каждые 10 секунд")

        try {
            setNotificationLanguage("en")
            assertEquals(english, featuredNotificationValues(surface))
            setNotificationLanguage("ru")
            assertEquals(russian, featuredNotificationValues(surface))
            assertEquals(listOf("Шумоподавление", "10 минут", "Обычный"), featuredNotificationValues(russianSurface))
        } finally {
            setNotificationLanguage("en")
        }
        assertEquals(english, featuredNotificationValues(surface))
        assertEquals(listOf("Noise canceling", "10 minutes", "Обычный"), featuredNotificationValues(russianSurface))
    }

    @Test
    fun featuredWindDetectionUsesLocalizedYesAndNoOnRussianStartup() {
        try {
            setNotificationLanguage("ru")
            for ((value, label) in listOf("true" to "Да", "false" to "Нет")) {
                val surface = featuredSurface(
                    "windNoiseDetected" to Setting.InformationSetting(value, if (value == "true") "Yes" else "No"),
                )
                assertEquals(listOf(label), featuredNotificationValues(surface))
            }
        } finally {
            setNotificationLanguage("en")
        }
    }

    @Test
    fun featuredActionsShowThatTheCurrentValueIsUnknown() {
        try {
            setNotificationLanguage("ru")
            val surface = featuredSurface(
                "resetButtonsToDefault" to Setting.Action(),
                "immersiveExperience" to Setting.ActionSelectSetting(Select(listOf("Disabled"), listOf("Disabled"))),
            )
            assertEquals(
                listOf("Текущее значение неизвестно", "Текущее значение неизвестно"),
                featuredNotificationValues(surface),
            )
        } finally {
            setNotificationLanguage("en")
        }
    }

    @Test
    fun featuredUserNamesAndOpaqueValuesStayAsReportedInRussian() {
        try {
            setNotificationLanguage("ru")
            val surface = featuredSurface(
                "customEqualizerProfile" to Setting.ModifiableSelectSetting(
                    Select(listOf("Normal"), listOf("Normal")),
                    "Normal",
                ),
                "firmwareVersion" to Setting.InformationSetting("Connected", "Connected"),
                "ambientSoundMode" to Setting.SelectSetting(
                    Select(listOf("NewCode"), listOf("New display")),
                    "NewCode",
                ),
            )
            assertEquals(listOf("Normal", "Connected", "New display"), featuredNotificationValues(surface))
        } finally {
            setNotificationLanguage("en")
        }
    }

    @Test
    fun featuredFactoryPresetAndAlarmDaysFollowTheSameSnapshotAcrossLanguages() {
        val catalog = loadParitySurfaces().getValue("A3954").catalog
        val preset = catalog.first { it.settingId == "presetEqualizerProfile" }
            .setting as Setting.PresetEqualizerProfileSelect
        val days = listOf("Monday", "Friday")
        val surface = featuredSurface(
            "presetEqualizerProfile" to preset.copy(value = "SoundcoreSignature"),
            "alarm1Repeat" to Setting.MultiSelectSetting(Select(days, days), days),
            "alarm2Repeat" to Setting.MultiSelectSetting(Select(days, days), emptyList()),
            "alarm5Repeat" to Setting.MultiSelectSetting(
                Select(listOf("Monday", "FutureDay"), listOf("Monday", "FutureDay")),
                listOf("Monday", "FutureDay"),
            ),
            "exportCustomEqualizerProfiles" to Setting.MultiSelectSetting(Select(days, days), days),
        )
        val withoutPreset = featuredSurface("presetEqualizerProfile" to preset.copy(value = null))
        assertFeaturedValuesAfterLanguageChange(
            listOf(surface, withoutPreset),
            russian = listOf(
                "Фирменное звучание Soundcore",
                "Понедельник, Пятница",
                "Нет",
                "Понедельник, FutureDay",
                "Monday, Friday",
                "Нет",
            ),
            english = listOf(
                "Soundcore Signature",
                "Monday, Friday",
                "None",
                "Monday, FutureDay",
                "Monday, Friday",
                "None",
            ),
        )
    }

    @Test
    fun featuredAdaptiveNoiseLevelsTranslateNamesAndKeepNumericValues() {
        val levels = listOf(
            Triple("Weak", "Слабый", "Weak"),
            Triple("Moderate", "Умеренный", "Moderate"),
            Triple("Strong", "Сильный", "Strong"),
            Triple("LowNoise", "Низкий уровень шума", "Low Noise"),
            Triple("MediumNoise", "Средний уровень шума", "Medium Noise"),
            Triple("HighNoise", "Высокий уровень шума", "High Noise"),
            Triple("3/5", "3/5", "3/5"),
        )
        assertFeaturedValuesAfterLanguageChange(
            levels.map { (code) ->
                featuredSurface("adaptiveNoiseCanceling" to Setting.InformationSetting(code, code))
            },
            russian = levels.map { it.second },
            english = levels.map { it.third },
        )
    }

    @Test
    fun featuredCaseLanguagesAndAudioOptionsUseLocalizedLabels() {
        val cases = listOf(
            Triple("caseLanguage" to "English", "Английский", "English"),
            Triple("caseLanguage" to "Japanese", "Японский", "Japanese"),
            Triple("caseLanguage" to "Chinese", "Китайский", "Chinese"),
            Triple("spatialAudioMode" to "Podcast", "Подкасты", "Podcast"),
            Triple("leftDoublePress" to "Lights", "Подсветка", "Lights"),
            Triple("listeningMode" to "Bluetooth", "Bluetooth", "Bluetooth"),
        )
        assertFeaturedValuesAfterLanguageChange(
            cases.map { (entry) ->
                val (id, value) = entry
                val options = Select(listOf(value), listOf(value))
                val setting = if (id == "leftDoublePress") {
                    Setting.OptionalSelectSetting(options, value)
                } else {
                    Setting.SelectSetting(options, value)
                }
                featuredSurface(id to setting)
            },
            russian = cases.map { it.second },
            english = cases.map { it.third },
        )
    }

    private fun assertFeaturedValuesAfterLanguageChange(
        surfaces: List<DeviceSurface.Ready>,
        russian: List<String>,
        english: List<String>,
    ) {
        try {
            setNotificationLanguage("ru")
            assertEquals(russian, surfaces.flatMap(::featuredNotificationValues))
        } finally {
            setNotificationLanguage("en")
        }
        assertEquals(english, surfaces.flatMap(::featuredNotificationValues))
    }

    @Test
    fun a3953FeaturedSettingNamesAndValuesUseTheAppLanguage() {
        val surface = loadParitySurfaces().getValue("A3953")
        val settingIds = listOf("ambientSoundPrompt", "pressSensitivity")

        try {
            setNotificationLanguage("ru")
            assertEquals(
                listOf("Подсказка о режиме окружающего звука: Включено", "Чувствительность нажатия: 0"),
                featuredNotificationLines(surface, settingIds),
            )
        } finally {
            setNotificationLanguage("en")
        }
        assertEquals(
            listOf("Ambient Sound Prompt: On", "Press Sensitivity: 0"),
            featuredNotificationLines(surface, settingIds),
        )
    }

    private fun setNotificationLanguage(language: String) {
        RuntimeEnvironment.setQualifiers(language)
        Native.initializeI18n(listOf(LanguageIdentifier(language, null, null, emptyList())))
    }

    private fun featuredSurface(vararg settings: Pair<String, Setting>): DeviceSurface.Ready =
        localizedReadySurface().copy(
            mode = null,
            ldac = null,
            catalog = settings.map { (id, value) ->
                val kind = when (value) {
                    is Setting.InformationSetting -> SessionSettingKind.INFORMATION
                    is Setting.Action, is Setting.ActionSelectSetting -> SessionSettingKind.ACTION
                    else -> SessionSettingKind.CONTROL
                }
                SessionCatalogEntry(id, "soundMode", kind, value, SessionAvailability.Available)
            },
        )

    private fun featuredNotificationValues(surface: DeviceSurface.Ready): List<String> =
        featuredNotificationLines(surface, surface.catalog.map { it.settingId }).map { it.substringAfter(": ") }

    private fun featuredNotificationLines(surface: DeviceSurface.Ready, settingIds: List<String>): List<String> {
        val notification = checkNotNull(
            ModularDeviceNotification.build(
                context,
                surface,
                DeviceSurfaceRevision(7L, ModularSessionToken(3L), 9L),
                ModularDeviceNotification.Content(featuredSettingIds = settingIds),
            ),
        )
        return notification.extras.getCharSequence(Notification.EXTRA_TEXT).toString().lines()
    }

    @Test
    @Config(qualifiers = "en")
    fun changingTheAppLanguageRenamesTheExistingChannelAndKeepsItsSettings() {
        val manager = context.getSystemService(NotificationManager::class.java)
        val revision = DeviceSurfaceRevision(7L, ModularSessionToken(3L), 9L)
        val content = ModularDeviceNotification.Content()
        val channelId = SystemNotificationChannels.deviceId(context)
        val existing = NotificationChannel(channelId, "Device connection", NotificationManager.IMPORTANCE_NONE)
            .apply {
                setShowBadge(false)
                enableLights(true)
                enableVibration(true)
            }
        manager.createNotificationChannel(existing)

        RuntimeEnvironment.setQualifiers("ru")
        ModularDeviceNotification.post(context, localizedReadySurface(), revision, content)
        val russian = manager.getNotificationChannel(channelId)
        assertEquals("Подключение устройства", russian.name.toString())
        assertEquals(NotificationManager.IMPORTANCE_NONE, russian.importance)
        assertFalse(russian.canShowBadge())
        assertTrue(russian.shouldShowLights())
        assertTrue(russian.shouldVibrate())

        RuntimeEnvironment.setQualifiers("en")
        ModularDeviceNotification.post(context, localizedReadySurface(), revision, content)
        val english = manager.getNotificationChannel(channelId)
        assertEquals("Device connection", english.name.toString())
        assertEquals(NotificationManager.IMPORTANCE_NONE, english.importance)
        assertEquals(listOf(channelId), manager.notificationChannels.map { it.id })
    }

    @Test
    fun disabledDeviceChannelAndAllowedAutoConnectChannelSurviveComponentRename() {
        assertPreservedChannels(NotificationManager.IMPORTANCE_NONE, NotificationManager.IMPORTANCE_LOW)
    }

    @Test
    fun allowedDeviceChannelAndDisabledAutoConnectChannelSurviveComponentRename() {
        assertPreservedChannels(NotificationManager.IMPORTANCE_LOW, NotificationManager.IMPORTANCE_NONE)
    }

    @Test
    fun restoredPendingWorkerUsesTheCompatibilityFactoryAndSkipsADeletedWidget() = runBlocking {
        val parameters = mockk<WorkerParameters>(relaxed = true)
        every { parameters.inputData } returns workDataOf(AppWidgetManager.EXTRA_APPWIDGET_ID to 972)
        val factory = SettingWidgetWorkerFactory()
        assertNull(factory.createWorker(context, "unknown.Worker", parameters))
        val worker = factory.createWorker(
            context,
            "com.oppzippy.openscq30.widget.InitializePinnedSettingWidget",
            parameters,
        ) as InitializePinnedSettingWidget
        assertEquals(ListenableWorker.Result.success(), worker.doWork())
    }

    @Test
    fun updatingLocalizedNamesDoesNotCreateUnusedChannels() {
        val manager = context.getSystemService(NotificationManager::class.java)
        SystemNotificationChannels.ensureDevice(context, createIfMissing = false)
        SystemNotificationChannels.ensureAutoConnect(context, createIfMissing = false)
        assertTrue(manager.notificationChannels.isEmpty())
    }

    @Test
    fun freshInstallCreatesDistinctOpenScl4Channels() {
        val manager = context.getSystemService(NotificationManager::class.java)
        SystemNotificationChannels.ensureDevice(context)
        SystemNotificationChannels.ensureAutoConnect(context)
        val device = "io.github.sckrat.openscl4.notification.device"
        val auto = "io.github.sckrat.openscl4.notification.autoConnect"
        assertEquals(setOf(device, auto), manager.notificationChannels.map { it.id }.toSet())
        assertEquals(device, SystemNotificationChannels.deviceId(context))
        assertEquals(auto, SystemNotificationChannels.autoConnectId(context))
    }

    private fun assertPreservedChannels(deviceImportance: Int, autoImportance: Int) {
        val manager = context.getSystemService(NotificationManager::class.java)
        // The channel IDs are opaque platform contracts, not derived from either the old or the new class name.
        val oldDevice = "com.oppzippy.openscq30.notification.DeviceServiceChannel"
        val oldAuto = "com.oppzippy.openscq30.notification.AutoConnectChannel"
        manager.createNotificationChannel(
            NotificationChannel(oldDevice, "Device", deviceImportance).apply {
                setShowBadge(false)
            },
        )
        manager.createNotificationChannel(
            NotificationChannel(oldAuto, "Auto", autoImportance).apply {
                setShowBadge(false)
            },
        )
        SystemNotificationChannels.ensureDevice(context)
        SystemNotificationChannels.ensureAutoConnect(context)
        val notification = ModularDeviceNotification.build(
            context,
            localizedReadySurface(),
            DeviceSurfaceRevision(7L, ModularSessionToken(3L), 9L),
        )
        assertEquals(oldDevice, notification?.channelId)
        assertEquals(oldAuto, SystemNotificationChannels.autoConnectId(context))
        assertEquals(setOf(oldDevice, oldAuto), manager.notificationChannels.map { it.id }.toSet())
        assertEquals(deviceImportance, manager.getNotificationChannel(oldDevice).importance)
        assertEquals(autoImportance, manager.getNotificationChannel(oldAuto).importance)
        assertFalse(manager.getNotificationChannel(oldDevice).canShowBadge())
        assertFalse(manager.getNotificationChannel(oldAuto).canShowBadge())
    }

    private fun assertNotification(surface: DeviceSurface, title: String, body: String, vararg actions: String) {
        val manager = context.getSystemService(NotificationManager::class.java)
        val revision = DeviceSurfaceRevision(7L, ModularSessionToken(3L), 9L)
        val content = ModularDeviceNotification.Content(
            quickPresets = listOf(
                VersionedQuickPresetNotificationSlot(slotIndex = 0, name = "Preset 1", revision = 2L),
            ),
        )
        ModularDeviceNotification.post(context, surface, revision, content)
        val notification = shadowOf(manager).getNotification(DeviceService.NOTIFICATION_ID)
        assertNotNull(notification)
        assertEquals(SystemNotificationChannels.deviceId(context), notification.channelId)
        assertEquals(title, notification.extras.getCharSequence(Notification.EXTRA_TITLE)?.toString())
        assertEquals(body, notification.extras.getCharSequence(Notification.EXTRA_TEXT)?.toString())
        assertEquals(actions.toList(), notification.actions.map { it.title.toString() })
    }

    private fun localizedReadySurface(): DeviceSurface.Ready = readySurface().copy(mode = SessionMode.NORMAL)

    @Test
    @Config(qualifiers = "en")
    fun all_forty_confirmed_model_catalogs_build_their_own_device_notification() {
        val surfaces = loadParitySurfaces()
        assertEquals(40, surfaces.size)
        val revision = DeviceSurfaceRevision(11L, ModularSessionToken(4L), 7L)

        for ((model, surface) in surfaces) {
            val info = surface.catalog.first {
                it.kind == SessionSettingKind.INFORMATION && it.setting is Setting.InformationSetting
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
            val expectedValues = when (info.settingId to setting.value) {
                "adaptiveNoiseCanceling" to "LowNoise" -> listOf("Low Noise")
                "adaptiveNoiseCanceling" to "MediumNoise" -> listOf("Medium Noise")
                "adaptiveNoiseCanceling" to "HighNoise" -> listOf("High Noise")
                else -> listOf(setting.value, setting.translatedValue)
            }
            assertTrue(
                "$model: notification must render its own ${info.settingId} row, got: $text",
                expectedValues.any { text.contains(it) },
            )
        }
    }

    @Test
    fun a3909NotificationShowsOnlyReportedBatteryRowsThroughTheSharedCatalog() {
        val (present, captured) = a3909Surfaces()
        val revision = DeviceSurfaceRevision(14L, ModularSessionToken(6L), 11L)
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
                    Setting.InformationSetting("1/5", "20%"),
                ),
                WidgetSetting.Information(
                    "batteryLevelRight",
                    Setting.InformationSetting("4/5", "80%"),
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
                    Setting.InformationSetting("5/5", "100%"),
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
                    (row.setting as Setting.InformationSetting).translatedValue == "0%"
            },
        )
    }

    @Test
    fun a3931AndA3935GestureRowsRenderInTheNotificationOnlyWhenTheCatalogPublishesThem() {
        val revision = DeviceSurfaceRevision(13L, ModularSessionToken(5L), 9L)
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
                        SessionCatalogEntry(
                            settingId = "twsStatus",
                            category = "miscellaneous",
                            kind = SessionSettingKind.INFORMATION,
                            setting = Setting.InformationSetting("Connected", "Connected"),
                            availability = SessionAvailability.Available,
                        ),
                    )
                    for (index in ids.indices) {
                        if (flags[index] == 1) {
                            add(
                                SessionCatalogEntry(
                                    settingId = ids[index],
                                    category = "buttonConfiguration",
                                    kind = SessionSettingKind.CONTROL,
                                    setting = Setting.OptionalSelectSetting(
                                        Select(options, options),
                                        initialValues[index],
                                    ),
                                    availability = SessionAvailability.Available,
                                ),
                            )
                        }
                    }
                }
                val surface = DeviceSurface.Ready(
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
            SessionCatalogEntry(
                settingId = "immersiveExperience",
                category = "miscellaneous",
                kind = SessionSettingKind.ACTION,
                setting = Setting.ActionSelectSetting(choices),
                availability = SessionAvailability.Available,
            ),
        )
        val surface = DeviceSurface.Ready(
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
        val revision = DeviceSurfaceRevision(3L, ModularSessionToken(9L), 11L)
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
        val json = Json.encodeToString<io.github.sckrat.openscl4.widget.SettingWidgetState>(rendered)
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
        val english = context.getString(R.string.session_write_acknowledgement_ambiguous)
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
        ).getString(R.string.session_write_acknowledgement_ambiguous)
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
    @OptIn(kotlinx.coroutines.ExperimentalCoroutinesApi::class)
    fun oldBackendPreferenceCannotDivertTheSavedDeviceOnUpgrade() = runTest {
        val raw = context.getSharedPreferences("preferences", Context.MODE_PRIVATE)
        val address = "00:00:00:00:00:01"
        for (flag in listOf(null, true, false)) {
            raw.edit().apply {
                if (flag == null) remove("modularSession") else putBoolean("modularSession", flag)
                putString("lastDeviceMacAddress", address)
                putBoolean("autoConnect", true)
            }.apply()
            val reloaded = Preferences(context)
            assertTrue(reloaded.autoConnect)
            val coordinator = mockk<AutoConnectCoordinator>(relaxed = true)
            every { coordinator.requestServiceStart(address, false, null, null, any()) } answers
                { lastArg<(Boolean) -> Boolean>()(true) }
            val connections = DeviceServiceConnections(coordinator, this)
            connections.select(requireNotNull(reloaded.lastDeviceMacAddress))
            advanceUntilIdle()
            assertEquals(address, connections.modularTargetAddress.value)
            verify(exactly = 1) { coordinator.requestServiceStart(address, false, null, null, any()) }
        }
    }

    @Test
    fun preferencesAndWhatsNewKeepTheirKeysAndValuesAcrossReloadedStores() {
        val preferences = Preferences(context)
        preferences.autoConnect = true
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

    @Test
    fun deviceActionsArePrivateAndBoundToThePublishedValue() {
        fun setting(value: String, sequence: Long = 7L) = DeviceActionReceiver.settingIntent(
            context,
            sequence,
            openId = 2L,
            snapshotRevision = 3L,
            settingId = "mode",
            value = Value.StringValue(value),
        )
        fun pending(intent: Intent) = PendingIntent.getBroadcast(context, 20, intent, PendingIntent.FLAG_IMMUTABLE)
        fun parse(intent: Intent) = DeviceActionReceiver.requestFromIntent(parcelRoundTrip(intent))

        val first = setting("Aa")
        val second = setting("BB")

        @Suppress("DEPRECATION")
        val receiver = context.packageManager.getReceiverInfo(requireNotNull(first.component), 0)
        assertFalse("only the app can deliver device actions", receiver.exported)
        assertEquals(pending(first), pending(setting("Aa")))
        assertFalse(pending(first) == pending(second))
        assertFalse(pending(first) == pending(setting("Aa", sequence = 8L)))
        assertEquals(Value.StringValue("Aa"), parse(shadowOf(pending(first)).savedIntent)?.value)
        assertEquals(Value.StringValue("BB"), parse(shadowOf(pending(second)).savedIntent)?.value)

        // Even current extras cannot resurrect an action from an earlier URI contract.
        assertNull(parse(Intent(first).setData(Uri.parse("openscl4://device-action/v0/"))))
        assertNull(parse(Intent(first).setData(null)))
        assertNull(parse(Intent(first).setData(second.data)))
        assertNull(parse(Intent(first).putExtra(DeviceActionRequest.EXTRA_SEQUENCE, 8L)))
    }

    @Test
    fun applyStoredQuickPresetIntentIdentityAndParcelExtrasKeepTheirStoredRevision() {
        val oldIntent = DeviceActionReceiver.applyStoredQuickPresetIntent(
            context,
            sequence = 7L,
            openId = 3L,
            snapshotRevision = 9L,
            model = "A3954",
            presetName = "Поездка",
            presetRevision = 4L,
        )
        val sameIntent = DeviceActionReceiver.applyStoredQuickPresetIntent(
            context,
            sequence = 7L,
            openId = 3L,
            snapshotRevision = 9L,
            model = "A3954",
            presetName = "Поездка",
            presetRevision = 4L,
        )
        val newerIntent = DeviceActionReceiver.applyStoredQuickPresetIntent(
            context,
            sequence = 7L,
            openId = 3L,
            snapshotRevision = 9L,
            model = "A3954",
            presetName = "Поездка",
            presetRevision = 5L,
        )
        assertTrue("the same stored revision keeps the intent identity", oldIntent.filterEquals(sameIntent))
        assertFalse(
            "another stored revision gets a distinct intent identity",
            oldIntent.filterEquals(newerIntent),
        )

        val oldPending = PendingIntent.getBroadcast(context, 100, oldIntent, PendingIntent.FLAG_IMMUTABLE)
        val newPending = PendingIntent.getBroadcast(context, 100, newerIntent, PendingIntent.FLAG_IMMUTABLE)
        assertEquals(100, shadowOf(oldPending).requestCode)
        assertTrue(
            "the slot action pending intent stays immutable",
            shadowOf(oldPending).flags and PendingIntent.FLAG_IMMUTABLE != 0,
        )
        assertEquals(
            "the old pending intent keeps the stored revision it was built for",
            4L,
            shadowOf(oldPending).savedIntent
                .getLongExtra(DeviceActionRequest.EXTRA_PRESET_REVISION, 0L),
        )
        assertEquals(
            5L,
            shadowOf(newPending).savedIntent
                .getLongExtra(DeviceActionRequest.EXTRA_PRESET_REVISION, 0L),
        )

        val content = ModularDeviceNotification.Content(
            quickPresets = listOf(
                VersionedQuickPresetNotificationSlot(0, "Поездка", 1L),
                VersionedQuickPresetNotificationSlot(1, "Ночь", 2L),
            ),
        )
        val notification = requireNotNull(
            ModularDeviceNotification.build(
                context,
                readySurface(),
                DeviceSurfaceRevision(7L, ModularSessionToken(3L), 9L),
                content,
            ),
        )
        val actions = notification.actions.orEmpty()
        val first = actions.first { it.title.toString() == "Поездка" }
        val second = actions.first { it.title.toString() == "Ночь" }
        assertEquals(100, shadowOf(first.actionIntent).requestCode)
        assertEquals(101, shadowOf(second.actionIntent).requestCode)
        assertEquals(
            1L,
            shadowOf(first.actionIntent).savedIntent
                .getLongExtra(DeviceActionRequest.EXTRA_PRESET_REVISION, 0L),
        )
        assertEquals(
            2L,
            shadowOf(second.actionIntent).savedIntent
                .getLongExtra(DeviceActionRequest.EXTRA_PRESET_REVISION, 0L),
        )

        val parceled = parcelRoundTrip(oldIntent)
        val parsed = DeviceActionReceiver.requestFromIntent(parceled)
        assertNotNull("a versioned quick preset intent survives a Parcel round-trip", parsed)
        assertEquals(4L, parsed?.presetRevision)
        assertEquals("Поездка", parsed?.presetName)

        val sentinel = parcelRoundTrip(
            Intent(oldIntent).putExtra(
                DeviceActionRequest.EXTRA_PRESET_REVISION,
                DeviceActionRequest.MISSING_LONG_EXTRA,
            ),
        )
        assertNull(
            "the sentinel revision is not a stored record version",
            DeviceActionReceiver.requestFromIntent(sentinel),
        )
        val missingIntent = Intent(oldIntent).apply {
            removeExtra(DeviceActionRequest.EXTRA_PRESET_REVISION)
        }
        val missing = parcelRoundTrip(missingIntent)
        assertNull(
            "an old notification without the version extra is refused",
            DeviceActionReceiver.requestFromIntent(missing),
        )

        // A record of a store written before record versions existed carries version 0, which is a
        // real version and not the absent sentinel.
        val zeroVersionIntent = DeviceActionReceiver.applyStoredQuickPresetIntent(
            context,
            sequence = 7L,
            openId = 3L,
            snapshotRevision = 9L,
            model = "A3954",
            presetName = "Поездка",
            presetRevision = 0L,
        )
        val zeroVersion = DeviceActionReceiver.requestFromIntent(parcelRoundTrip(zeroVersionIntent))
        assertNotNull("a record of version 0 still forms a complete request", zeroVersion)
        assertEquals(0L, zeroVersion?.presetRevision)

        val disconnect = DeviceActionReceiver.disconnectIntent(context, sequence = 7L)
        val parceledDisconnect = parcelRoundTrip(disconnect)
        val parsedDisconnect = DeviceActionReceiver.requestFromIntent(parceledDisconnect)
        assertNotNull(parsedDisconnect)
        assertNull("the absent open ID sentinel survives the parcel", parsedDisconnect?.openId)
        assertNull("the absent snapshot revision sentinel survives the parcel", parsedDisconnect?.snapshotRevision)
        assertEquals(7L, parsedDisconnect?.sequence)
    }

    /**
     * R11: an old notification button after the record was edited.
     *
     * The broadcast entry point is substituted: `DeviceActionHandler` and
     * `applyStoredQuickPreset` stand in for `DeviceActionReceiver.onReceive`, which needs a
     * Hilt-injected component this host-JVM check deliberately runs without. Everything below the
     * entry point is production code, and the intent is the one the real notification builder made.
     */
    @Test
    fun anOldNotificationButtonAfterAnEditIsRefusedWithoutAWriteFrame() = runBlocking {
        val bridge = FakeModularSessionBridge()
        val service = ModularDeviceService(Dispatchers.Unconfined) { bridge }
        try {
            service.openSession()
            bridge.emitReady()
            val published = service.publishedSession.value
            val token = requireNotNull(published.token)
            val revision = DeviceSurfaceRevision(
                sequence = 7L,
                sessionToken = token,
                snapshotRevision = published.view.revision.toLong(),
            )
            val content = ModularDeviceNotification.Content(
                quickPresets = listOf(VersionedQuickPresetNotificationSlot(0, "Поездка", 1L)),
            )
            val notification = requireNotNull(
                ModularDeviceNotification.build(context, readySurface(), revision, content),
            )
            val action = notification.actions.orEmpty().first { it.title.toString() == "Поездка" }
            val oldRequest = requireNotNull(
                DeviceActionReceiver.requestFromIntent(shadowOf(action.actionIntent).savedIntent),
            )
            assertEquals(1L, oldRequest.presetRevision)

            // The record is edited after the notification was built; the old button still carries 1.
            bridge.storedPresetRevisions["A3954" to "Поездка"] = 2uL
            val library = FakeStoredQuickPresetLibrary().apply {
                applyHandler = { model, name, presetRevision ->
                    service.applyStoredQuickPreset(
                        store = "store",
                        model = model,
                        name = name,
                        presetRevision = presetRevision,
                        snapshotRevision = published.view.revision.toLong(),
                        sessionToken = token,
                    ).toSessionStoredPresetResult()
                }
            }
            val applications = StoredPresetApplications(
                service,
                MutableStateFlow(DeviceSessionState(revision.sequence, published.view.toSessionView(), token)),
            )
            var applied: SessionStoredPresetResult? = null
            val handler = DeviceActionHandler(
                currentSequence = { revision.sequence },
                processId = oldRequest.processId,
                disconnect = {},
                retry = {},
                applyStoredQuickPreset = { request ->
                    applied = applyStoredQuickPreset(request, library, applications)
                },
                currentSnapshotRevision = { revision.snapshotRevision },
                currentOpenId = { token.openId },
                timeoutMillis = 1_000L,
            )

            assertEquals(DeviceActionHandler.Result.Accepted, handler.handle(oldRequest))
            val result = requireNotNull(applied)
            assertEquals(
                SessionWriteOutcome.Rejected(SessionRejection.STALE_STORED_PRESET),
                result.outcome,
            )
            assertEquals(0L, result.presetRevision)
            assertEquals(
                "the old notification command carries the version it was built for to the bridge",
                1uL,
                bridge.storedPresetApplyCalls.single().presetRevision,
            )
            assertTrue(
                "the stale notification sends no write frame",
                bridge.storedPresetApplies.isEmpty(),
            )

            // An old-format intent without any version extra is refused before even reaching the bridge.
            val oldFormat = Intent(context, DeviceActionReceiver::class.java).apply {
                data = Uri.parse(
                    "openscl4://device-action/v1/QUICK_PRESET/7/${oldRequest.processId}/" +
                        "${token.openId}/${revision.snapshotRevision}/preset/A3954/Поездка",
                )
                putExtra(DeviceActionRequest.EXTRA_ACTION, DeviceActionRequest.ACTION_QUICK_PRESET_NAME)
                putExtra(DeviceActionRequest.EXTRA_SEQUENCE, 7L)
                putExtra(DeviceActionRequest.EXTRA_PROCESS_ID, oldRequest.processId)
                putExtra(DeviceActionRequest.EXTRA_OPEN_ID, token.openId)
                putExtra(DeviceActionRequest.EXTRA_SNAPSHOT_REVISION, revision.snapshotRevision)
                putExtra(DeviceActionRequest.EXTRA_PRESET_MODEL, "A3954")
                putExtra(DeviceActionRequest.EXTRA_PRESET_NAME, "Поездка")
            }
            val oldFormatRequest = DeviceActionReceiver.requestFromIntent(oldFormat)
            assertNull("an old-format notification is not a complete request", oldFormatRequest)
            assertTrue(
                "the refused old-format notification never reaches the bridge",
                bridge.storedPresetApplyCalls.size == 1,
            )

            assertNull(applications.current.lastAppliedPreset)
            val updated = requireNotNull(
                ModularDeviceNotification.build(
                    context,
                    readySurface(),
                    revision,
                    content.copy(quickPresets = listOf(VersionedQuickPresetNotificationSlot(0, "Поездка", 2L))),
                ),
            )
            val fresh = updated.actions.orEmpty().single { it.title.toString() == "Поездка" }
            val freshRequest = requireNotNull(
                DeviceActionReceiver.requestFromIntent(shadowOf(fresh.actionIntent).savedIntent),
            )
            assertEquals(DeviceActionHandler.Result.Accepted, handler.handle(freshRequest))
            assertEquals(StoredQuickPresetIdentity("Поездка", 2L), applications.current.lastAppliedPreset)
            assertEquals(revision.sequence + 1, applications.current.sequence)
            assertEquals(listOf("A3954" to "Поездка"), bridge.storedPresetApplies)
        } finally {
            service.closeSession()
        }
    }

    /**
     * R12: a delayed old notification button after the record was recreated under the same name.
     *
     * The broadcast entry point is substituted the same way as in R11: the handler and the surface
     * apply function stand in for the injected receiver, while the notification, its intent and the
     * whole version check below the entry point are the production ones.
     */
    @Test
    fun aDelayedOldNotificationButtonAfterARecreateIsRefusedWithoutAWriteFrame() = runBlocking {
        val bridge = FakeModularSessionBridge()
        val service = ModularDeviceService(Dispatchers.Unconfined) { bridge }
        try {
            service.openSession()
            bridge.emitReady()
            val published = service.publishedSession.value
            val token = requireNotNull(published.token)
            val revision = DeviceSurfaceRevision(
                sequence = 7L,
                sessionToken = token,
                snapshotRevision = published.view.revision.toLong(),
            )
            val content = ModularDeviceNotification.Content(
                quickPresets = listOf(VersionedQuickPresetNotificationSlot(0, "Поездка", 1L)),
            )
            val notification = requireNotNull(
                ModularDeviceNotification.build(context, readySurface(), revision, content),
            )
            val action = notification.actions.orEmpty().first { it.title.toString() == "Поездка" }
            val capturedIntent = shadowOf(action.actionIntent).savedIntent
            val request = requireNotNull(DeviceActionReceiver.requestFromIntent(capturedIntent))
            assertEquals(1L, request.presetRevision)

            val library = FakeStoredQuickPresetLibrary().apply {
                applyHandler = { model, name, presetRevision ->
                    service.applyStoredQuickPreset(
                        store = "store",
                        model = model,
                        name = name,
                        presetRevision = presetRevision,
                        snapshotRevision = published.view.revision.toLong(),
                        sessionToken = token,
                    ).toSessionStoredPresetResult()
                }
            }
            val applications = StoredPresetApplications(
                service,
                MutableStateFlow(DeviceSessionState(revision.sequence, published.view.toSessionView(), token)),
            )
            var applied: SessionStoredPresetResult? = null
            val handler = DeviceActionHandler(
                currentSequence = { revision.sequence },
                processId = request.processId,
                disconnect = {},
                retry = {},
                applyStoredQuickPreset = { queued ->
                    applied = applyStoredQuickPreset(queued, library, applications)
                },
                currentSnapshotRevision = { revision.snapshotRevision },
                currentOpenId = { token.openId },
                timeoutMillis = 1_000L,
            )

            // Execution is delayed after goAsync(): the record changes, then is deleted and recreated.
            bridge.storedPresetRevisions["A3954" to "Поездка"] = 2uL
            assertEquals(DeviceActionHandler.Result.Accepted, handler.handle(request))
            assertTrue(
                "an edited record refuses the delayed old button without a frame",
                bridge.storedPresetApplies.isEmpty(),
            )
            assertEquals(
                SessionWriteOutcome.Rejected(SessionRejection.STALE_STORED_PRESET),
                requireNotNull(applied).outcome,
            )
            assertEquals(0L, requireNotNull(applied).presetRevision)

            // The record is recreated under the same name with a third version; the delayed button still
            // carries version 1 and stays refused.
            bridge.storedPresetRevisions["A3954" to "Поездка"] = 3uL
            applied = null
            assertEquals(DeviceActionHandler.Result.Accepted, handler.handle(request))
            assertEquals(
                SessionWriteOutcome.Rejected(SessionRejection.STALE_STORED_PRESET),
                requireNotNull(applied).outcome,
            )
            assertEquals(0L, requireNotNull(applied).presetRevision)
            assertTrue("neither delayed attempt sent a write frame", bridge.storedPresetApplies.isEmpty())
            assertEquals(
                listOf(1uL, 1uL),
                bridge.storedPresetApplyCalls.map { it.presetRevision },
            )
        } finally {
            service.closeSession()
        }
    }

    private fun parcelRoundTrip(intent: Intent): Intent {
        val parcel = Parcel.obtain()
        try {
            intent.writeToParcel(parcel, 0)
            parcel.setDataPosition(0)
            return Intent.CREATOR.createFromParcel(parcel)
        } finally {
            parcel.recycle()
        }
    }

    private fun readySurface(): DeviceSurface.Ready = DeviceSurface.Ready(
        deviceLabel = "A3954",
        firmware = "04.29",
        mode = SessionMode.NOISE_CANCELING,
        equalizerGains = List(10) { 0 },
        ldac = true,
        ldacAvailability = SessionAvailability.Available,
        writable = true,
        revision = 9L,
    )

    /**
     * The A3909 catalog shape from the 40-model fixture plus one reconstructed present-left
     * variant. The two reported percentages ("20%" and "80%") are literal legacy
     * `dual_battery(5)` expectations for raw steps 1 and 4, not derived from a mock.
     */
    private fun a3909Surfaces(): Pair<DeviceSurface.Ready, DeviceSurface.Ready> {
        val captured = loadParitySurfaces().getValue("A3909")
        val entries = captured.catalog.toMutableList()
        val rightIndex = entries.indexOfFirst { it.settingId == "batteryLevelRight" }
        assertTrue("the A3909 fixture carries its right battery row", rightIndex >= 0)
        entries[rightIndex] = entries[rightIndex].copy(
            setting = Setting.InformationSetting("4/5", "80%"),
        )
        entries.add(
            rightIndex,
            SessionCatalogEntry(
                settingId = "batteryLevelLeft",
                category = "deviceInformation",
                kind = SessionSettingKind.INFORMATION,
                setting = Setting.InformationSetting("1/5", "20%"),
                availability = SessionAvailability.Available,
            ),
        )
        return captured.copy(catalog = entries) to captured
    }
}
