package io.github.sckrat.openscl4

import android.app.Notification
import android.app.NotificationManager
import android.content.Context
import android.os.ParcelFileDescriptor
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasScrollAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToNode
import androidx.datastore.preferences.core.Preferences
import androidx.glance.appwidget.AppWidgetId
import androidx.glance.appwidget.state.getAppWidgetState
import androidx.glance.appwidget.state.updateAppWidgetState
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ViewModelProvider
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.rule.GrantPermissionRule
import dagger.hilt.EntryPoint
import dagger.hilt.InstallIn
import dagger.hilt.android.EntryPointAccessors
import dagger.hilt.android.testing.HiltAndroidTest
import dagger.hilt.components.SingletonComponent
import io.github.sckrat.openscl4.actions.addAndConnectToDemoDevice
import io.github.sckrat.openscl4.features.autoconnect.AutoConnectCoordinator
import io.github.sckrat.openscl4.features.autoconnect.DisconnectOutcome
import io.github.sckrat.openscl4.features.modular.DeviceActionReceiver
import io.github.sckrat.openscl4.features.modular.DeviceSessionState
import io.github.sckrat.openscl4.features.modular.DeviceSurface
import io.github.sckrat.openscl4.features.modular.DeviceSurfacePresenter
import io.github.sckrat.openscl4.features.modular.DeviceSurfaceRevision
import io.github.sckrat.openscl4.features.modular.DeviceTile
import io.github.sckrat.openscl4.features.modular.ModularDeviceService
import io.github.sckrat.openscl4.features.modular.ModularSessionToken
import io.github.sckrat.openscl4.features.modular.SessionConnection
import io.github.sckrat.openscl4.features.modular.SessionFailure
import io.github.sckrat.openscl4.features.modular.SessionIoStage
import io.github.sckrat.openscl4.features.modular.SessionMode
import io.github.sckrat.openscl4.features.modular.SessionReadOnlyReason
import io.github.sckrat.openscl4.features.modular.SessionTransportFailure
import io.github.sckrat.openscl4.features.modular.SessionView
import io.github.sckrat.openscl4.features.modular.snapshot
import io.github.sckrat.openscl4.features.modular.summaryRes
import io.github.sckrat.openscl4.features.modular.toSurface
import io.github.sckrat.openscl4.features.preferences.SoundModesView
import io.github.sckrat.openscl4.features.soundcoredevice.service.DeviceService
import io.github.sckrat.openscl4.features.statusnotification.SystemNotificationChannels
import io.github.sckrat.openscl4.features.statusnotification.storage.FeaturedSettingSlot
import io.github.sckrat.openscl4.features.statusnotification.storage.FeaturedSettingSlotDao
import io.github.sckrat.openscl4.lib.bindings.ModularRejection
import io.github.sckrat.openscl4.lib.bindings.ModularWriteResult
import io.github.sckrat.openscl4.lib.bindings.translateDeviceModel
import io.github.sckrat.openscl4.lib.bindings.translateSettingId
import io.github.sckrat.openscl4.lib.bindings.translateValue
import io.github.sckrat.openscl4.lib.wrapper.Setting
import io.github.sckrat.openscl4.lib.wrapper.Value
import io.github.sckrat.openscl4.lib.wrapper.toValue
import io.github.sckrat.openscl4.ui.AppRootViewModel
import io.github.sckrat.openscl4.widget.MODULAR_CONNECTION_READY
import io.github.sckrat.openscl4.widget.MODULAR_CONNECTION_RECONNECTING
import io.github.sckrat.openscl4.widget.SettingWidget
import io.github.sckrat.openscl4.widget.SettingWidgetState
import io.github.sckrat.openscl4.widget.WidgetSetting
import io.github.sckrat.openscl4.widget.widgetConfigurationSource
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/**
 * System surfaces (#430) on the emulator: the foreground notification, its action
 * contract, the Glance widget state/configuration, the LDAC tile state and the lifecycle of the
 * foreground service. The assertions run against the real Android service and the virtual A3954
 * demo of the shared modular session; no transport failure is injected here (Reconnecting/ReadOnly
 * are exercised through the real presenter and Android sink with a synthetic projection).
 */
@HiltAndroidTest
class ModularSystemSurfacesInstrumentedTest : AppRootTestBase() {
    @get:Rule(order = 0)
    val notificationPermissionRule: GrantPermissionRule =
        GrantPermissionRule.grant(android.Manifest.permission.POST_NOTIFICATIONS)

    private val context: Context
        get() = InstrumentationRegistry.getInstrumentation().targetContext

    private val notificationManager: NotificationManager
        get() = context.getSystemService(NotificationManager::class.java)

    private val modelName: String
        get() = translateDeviceModel("SoundcoreA3954")

    private data class Connected(
        val viewModel: AppRootViewModel,
        val state: DeviceSessionState,
        val service: ModularDeviceService,
        val coordinator: AutoConnectCoordinator,
        val presenter: DeviceSurfacePresenter,
        val subscriptionsBefore: Long,
    )

    @After
    fun stopDeviceServiceAfterTest() {
        val activity = composeRule.activity
        val viewModel = ViewModelProvider(activity)[AppRootViewModel::class.java]
        composeRule.runOnIdle { viewModel.stopDeviceService() }
        await("the service and session stop after the test") {
            !DeviceService.isRunning.value && !modularEntryPoint().modularDeviceService().isOpen
        }
    }

    @Test
    fun foregroundNotificationUsesTheSharedSnapshotAndOnePublisher() {
        val connected = connectReady()
        val snapshot = requireNotNull(connected.state.snapshot())
        val address = connected.viewModel.modularScreenState.value?.address
            ?: error("the selection has no saved address")
        assertTrue(DeviceService.isRunning.value)
        assertTrue(connected.service.isOpen)

        val title = getString(R.string.device_action_notification_connected, "A3954")
        val notification = awaitDeviceNotification("the device notification") {
            notificationTitle(it) == title
        }
        val postTimeBefore = deviceNotificationPostTime(title)
        val text = notificationText(notification)
        val modeLine = getString(
            R.string.device_action_notification_mode,
            getString(requireNotNull(snapshot.mode).summaryRes()),
        )
        assertTrue("the notification carries the confirmed mode: $text", text.contains(modeLine))
        snapshot.ldac?.let { ldac ->
            val ldacLine = getString(
                R.string.device_action_notification_ldac,
                getString(if (ldac.enabled) R.string.session_ldac_on else R.string.session_ldac_off),
            )
            assertTrue("the notification carries the confirmed LDAC flag: $text", text.contains(ldacLine))
        }
        assertEquals("the closed mode has one notification on the device channel", 1, deviceNotifications().size)
        assertEquals(SystemNotificationChannels.deviceId(context), notification.channelId)
        assertEquals(
            "the channel is the shared modular device channel",
            getString(R.string.device_action_notification_channel),
            notificationManager.getNotificationChannel(SystemNotificationChannels.deviceId(context))?.name,
        )
        assertFalse(
            "the notification must not reveal a MAC address",
            MAC_ADDRESS.containsMatchIn(title + "\n" + text),
        )
        assertFalse("the saved device address must not enter the notification", title.contains(address))
        assertFalse("the saved device address must not enter the notification text", text.contains(address))
        assertFalse("the notification must not reveal a serial number", text.contains("DEMO0000000"))
        assertTrue(
            "the device screen must not show the saved address",
            composeRule.onAllNodes(hasText(address, substring = true)).fetchSemanticsNodes().isEmpty(),
        )

        val before = connected.state
        composeRule.runOnIdle {
            connected.viewModel.submitSettingWrites(
                requireNotNull(connected.viewModel.modularScreenState.value),
                listOf("ambientSoundMode" to Value.StringValue("Normal")),
            )
        }
        val normal = awaitRootState(connected.viewModel) {
            it.sequence > before.sequence && it.snapshot()?.mode == SessionMode.NORMAL
        }
        val normalLine = getString(
            R.string.device_action_notification_mode,
            getString(SessionMode.NORMAL.summaryRes()),
        )
        awaitDeviceNotification("the notification follows the confirmed mode revision") {
            notificationTitle(it) == title && notificationText(it).contains(normalLine)
        }
        assertEquals("updating the revision must not add a second device notification", 1, deviceNotifications().size)
        assertTrue(
            "the same notification was updated in place",
            deviceNotificationPostTime(title) >= postTimeBefore,
        )
        assertTrue(normal.sequence > before.sequence)
    }

    @Test
    fun notificationRendersConfiguredFeaturedSettingsFromTheSameCatalog() {
        val dao = modularEntryPoint().featuredSettingSlotDao()
        val slotModel = "SoundcoreA3954"
        runBlocking { dao.upsert(FeaturedSettingSlot(slotModel, 0, "batteryLevelLeft")) }
        try {
            val connected = connectReady()
            val entry = connected.state.snapshot()!!.catalog.single { it.settingId == "batteryLevelLeft" }
            val expected = getString(
                R.string.setting_id_with_value,
                translateSettingId("batteryLevelLeft"),
                translateValue(entry.setting, entry.setting.toValue()),
            )
            val notification = awaitDeviceNotification("the configured featured setting appears") {
                notificationText(it).contains(expected)
            }
            assertTrue(notificationText(notification).contains(translateSettingId("batteryLevelLeft")))
            assertFalse(notificationText(notification).contains("DEMO0000000"))
        } finally {
            runBlocking { dao.delete(slotModel, 0) }
        }
    }

    @Test
    fun notificationActionsRequireTheCurrentSequenceAndSnapshotRevisionAndDisconnectStopsTheService() {
        val connected = connectReady()
        val title = getString(R.string.device_action_notification_connected, "A3954")
        val address = connected.viewModel.modularScreenState.value?.address
            ?: error("the selection has no saved address")
        val initial = connected.state
        val initialNotification = awaitDeviceNotification("initial notification for the action test") {
            notificationTitle(it) == title
        }
        val staleDisconnect = disconnectAction(initialNotification)
        val initialNotifications = deviceNotifications().size

        // A confirmed mode write publishes a new surface revision, so the captured action is stale.
        composeRule.runOnIdle {
            connected.viewModel.submitSettingWrites(
                requireNotNull(connected.viewModel.modularScreenState.value),
                listOf("ambientSoundMode" to Value.StringValue("Normal")),
            )
        }
        val normal = awaitRootState(connected.viewModel) {
            it.sequence > initial.sequence && it.snapshot()?.mode == SessionMode.NORMAL
        }
        awaitDeviceNotification("the notification is replaced for the new revision") {
            notificationTitle(it) == title &&
                notificationText(it).contains(
                    getString(
                        R.string.device_action_notification_mode,
                        getString(SessionMode.NORMAL.summaryRes()),
                    ),
                )
        }
        assertEquals(initialNotifications, deviceNotifications().size)

        // The coordinator itself returns a typed stale outcome without releasing the current session.
        assertEquals(
            DisconnectOutcome.STALE_REVISION,
            runBlocking {
                connected.coordinator.disconnectSession(
                    expectedSession = initial.sessionToken,
                    expectedRevision = initial.sequence,
                )
            },
        )
        assertTrue(connected.service.isOpen)

        // Sending the old PendingIntent must not close the confirmed session.
        clearActionLog()
        staleDisconnect.send()
        awaitActionLog("ignored a stale device action: STALE_REVISION")
        assertTrue("a stale sequence action must not close the session", connected.service.isOpen)
        assertTrue(DeviceService.isRunning.value)
        assertTrue(connected.coordinator.sessionState.value.view.connection is SessionConnection.Ready)
        assertEquals(
            title,
            notificationTitle(
                awaitDeviceNotification("notification stays") {
                    notificationTitle(it) ==
                        title
                },
            ),
        )

        // The same sequence with an older snapshot revision is refused as well.
        val current = connected.coordinator.sessionState.value
        clearActionLog()
        context.sendBroadcast(
            DeviceActionReceiver.disconnectIntent(
                context,
                current.sequence,
                current.sessionToken?.openId,
                current.view.revision - 1,
            ),
        )
        awaitActionLog("ignored a stale device action: STALE_REVISION")
        assertTrue("a stale snapshotRevision action must not close the session", connected.service.isOpen)
        assertTrue(connected.coordinator.sessionState.value.view.connection is SessionConnection.Ready)
        assertEquals(connected.subscriptionsBefore + 1, connected.service.subscriptionCount)

        // A matching sequence and revision with another open ID is refused too.
        val now = connected.coordinator.sessionState.value
        clearActionLog()
        context.sendBroadcast(
            DeviceActionReceiver.disconnectIntent(
                context,
                now.sequence,
                requireNotNull(now.sessionToken).openId + 1,
                now.view.revision,
            ),
        )
        awaitActionLog("ignored a stale device action: STALE_SESSION")
        assertTrue("another session token must not close the session", connected.service.isOpen)
        assertTrue(connected.coordinator.sessionState.value.view.connection is SessionConnection.Ready)
        assertEquals(
            DisconnectOutcome.STALE_SESSION,
            runBlocking {
                connected.coordinator.disconnectSession(
                    expectedSession = ModularSessionToken(requireNotNull(now.sessionToken).openId + 1),
                    expectedRevision = now.sequence,
                )
            },
        )
        assertTrue(connected.service.isOpen)

        // The current notification's Disconnect action reaches the coordinator and stops the service.
        val fresh = awaitDeviceNotification("current notification before disconnect") {
            notificationTitle(it) == title &&
                notificationText(it).contains(
                    getString(
                        R.string.device_action_notification_mode,
                        getString(SessionMode.NORMAL.summaryRes()),
                    ),
                )
        }
        disconnectAction(fresh).send()
        await("the current Disconnect action closes the session and stops the service", uiTimeoutMillis()) {
            !connected.service.isOpen &&
                !DeviceService.isRunning.value &&
                connected.coordinator.sessionState.value.view.connection is SessionConnection.Closed
        }
        await("the device notification is removed after disconnect") { deviceNotifications().isEmpty() }

        // Selecting the saved device again (the standard retry path) starts a fresh session and service.
        val subscriptionsAfterClose = connected.service.subscriptionCount
        composeRule.runOnIdle { connected.viewModel.selectDevice(address) }
        val reopened = awaitRootState(connected.viewModel) {
            it.sequence > normal.sequence && it.view.connection is SessionConnection.Ready
        }
        assertTrue("reopening starts the foreground service again", DeviceService.isRunning.value)
        assertTrue(
            "reopening opens exactly one new subscription",
            connected.service.subscriptionCount == subscriptionsAfterClose + 1,
        )
        assertNotEquals("reopening starts a new session", normal.sessionToken, reopened.sessionToken)
        awaitDeviceNotification("the reopened session publishes its notification again") {
            notificationTitle(it) == title
        }
        assertEquals(1, deviceNotifications().size)
    }

    @Test
    fun glanceWidgetReadsTheSharedCatalogAndWritesWithTheSessionRevision() {
        val connected = connectReady()
        val address = requireNotNull(connected.viewModel.modularScreenState.value?.address)
        val widget = SettingWidget()
        val glanceId = AppWidgetId(430_430)
        val slotModel = "SoundcoreA3954"
        try {
            runBlocking {
                updateAppWidgetState(context, glanceId) { preferences ->
                    preferences[SettingWidget.settingIdsKey(slotModel)] =
                        setOf("ambientSoundMode", "ldac", "batteryLevelLeft")
                }
            }
            val before = connected.state
            val beforeSurface = before.view.toSurface()
            val beforeRevision = DeviceSurfaceRevision(
                before.sequence,
                before.sessionToken,
                before.view.revision,
            )
            assertTrue(
                "the widget state is written for the synthetic placed widget",
                runBlocking { widget.updateState(context, glanceId, beforeSurface, beforeRevision) },
            )

            val state = readWidgetState(widget, glanceId)
            assertEquals(430_430, glanceId.appWidgetId)
            assertEquals(before.sequence, state.sequence)
            assertEquals(before.view.revision, state.snapshotRevision)
            assertEquals(before.sessionToken?.openId, state.openId)
            assertEquals(
                listOf("ambientSoundMode", "ldac", "batteryLevelLeft"),
                state.rows.map { row -> row.settingId() },
            )
            val ambientRow = state.rows.first { row -> row.settingId() == "ambientSoundMode" }
            assertTrue(
                "the configured mode row is editable on a confirmed snapshot",
                ambientRow is WidgetSetting.Editable,
            )
            val beforeReady = beforeSurface as DeviceSurface.Ready
            val modeEntry = beforeReady.catalog.single { it.settingId == "ambientSoundMode" }
            assertEquals(
                "the row carries the confirmed mode value",
                modeEntry.setting,
                (ambientRow as WidgetSetting.Editable).setting,
            )
            val batteryRow = state.rows.first { row -> row.settingId() == "batteryLevelLeft" }
            assertTrue(
                "a confirmed information row is a value without a control",
                batteryRow is WidgetSetting.Information,
            )
            val storedJson = Json.encodeToString<SettingWidgetState>(state)
            assertFalse("the widget state must not carry the saved address", storedJson.contains(address))
            assertFalse("the widget state must not carry a serial number", storedJson.contains("DEMO0000000"))

            val source = widgetConfigurationSource(connected.coordinator.sessionState.value)
            assertNotNull("the configuration source is available", source)
            assertEquals(slotModel, source?.modelKey)
            val configuredIds = source?.categories.orEmpty().flatMap { it.second }.toSet()
            assertTrue("ambientSoundMode", "ambientSoundMode" in configuredIds)
            assertTrue("ldac", "ldac" in configuredIds)
            assertTrue("batteryLevelLeft", "batteryLevelLeft" in configuredIds)

            // A widget control sends its write action with sequence, token and snapshotRevision.
            context.sendBroadcast(
                DeviceActionReceiver.settingIntent(
                    context,
                    state.sequence,
                    state.openId,
                    state.snapshotRevision,
                    "ambientSoundMode",
                    Value.StringValue("Normal"),
                ),
            )
            val normal = awaitRootState(connected.viewModel) {
                it.sequence > before.sequence && it.snapshot()?.mode == SessionMode.NORMAL
            }
            assertTrue(normal.view.revision > before.view.revision)

            val afterSurface = normal.view.toSurface()
            val afterRevision = DeviceSurfaceRevision(
                normal.sequence,
                normal.sessionToken,
                normal.view.revision,
            )
            assertTrue(runBlocking { widget.updateState(context, glanceId, afterSurface, afterRevision) })
            val updated = readWidgetState(widget, glanceId)
            assertEquals(normal.sequence, updated.sequence)
            assertEquals(normal.view.revision, updated.snapshotRevision)
            val updatedMode = updated.rows.first { row -> row.settingId() == "ambientSoundMode" }
            assertTrue(updatedMode is WidgetSetting.Editable)
            assertEquals(
                "the widget row confirms the new mode after a fresh revision",
                "Normal",
                (updatedMode as WidgetSetting.Editable).setting.let { (it as Setting.SelectSetting).value },
            )
        } finally {
            runBlocking {
                updateAppWidgetState(context, glanceId) { preferences ->
                    preferences.remove(SettingWidget.STATE_KEY)
                    preferences.remove(SettingWidget.settingIdsKey(slotModel))
                }
            }
        }
    }

    @Test
    fun ldacTileStateAndWriteUseTheSessionRevisionAndRefuseStaleSnapshots() {
        val connected = connectReady()
        val initial = connected.state
        await("the LDAC tile state follows the shared snapshot") {
            DeviceTile.state.value?.snapshotRevision == initial.view.revision
        }
        val tile = requireNotNull(DeviceTile.state.value)
        val initialLdac = requireNotNull(initial.snapshot()?.ldac).enabled
        assertEquals(initialLdac, tile.enabled)
        assertTrue(tile.writable)
        assertEquals(initial.sessionToken?.openId, tile.sessionToken?.openId)
        assertEquals(initial.view.revision, tile.snapshotRevision)

        val token = requireNotNull(tile.sessionToken)
        val changed = runBlocking {
            connected.service.writeSetting(
                settingId = "ldac",
                value = Value.BoolValue(!initialLdac),
                snapshotRevision = tile.snapshotRevision,
                sessionToken = token,
            )
        }
        assertTrue("the LDAC write is confirmed: $changed", changed is ModularWriteResult.Applied)
        val toggled = awaitRootState(connected.viewModel) {
            it.view.revision > initial.view.revision && it.snapshot()?.ldac?.enabled == !initialLdac
        }
        await("the tile state follows the confirmed LDAC flag") {
            DeviceTile.state.value?.enabled == !initialLdac &&
                DeviceTile.state.value?.snapshotRevision == toggled.view.revision
        }

        val stale = runBlocking {
            connected.service.writeSetting(
                settingId = "ldac",
                value = Value.BoolValue(initialLdac),
                snapshotRevision = tile.snapshotRevision,
                sessionToken = token,
            )
        }
        assertEquals(ModularWriteResult.Rejected(ModularRejection.STALE_REVISION), stale)
        assertEquals(!initialLdac, connected.coordinator.sessionState.value.snapshot()?.ldac?.enabled)

        // Restore the confirmed initial value through the same revision-bound tile write.
        val freshTile = requireNotNull(DeviceTile.state.value)
        val restored = runBlocking {
            connected.service.writeSetting(
                settingId = "ldac",
                value = Value.BoolValue(initialLdac),
                snapshotRevision = freshTile.snapshotRevision,
                sessionToken = requireNotNull(freshTile.sessionToken),
            )
        }
        assertTrue("restoring LDAC is confirmed: $restored", restored is ModularWriteResult.Applied)
        awaitRootState(connected.viewModel) {
            it.view.revision > toggled.view.revision && it.snapshot()?.ldac?.enabled == initialLdac
        }
    }

    @Test
    fun reconnectingAndReadOnlyProjectionsKeepTheLastValuesWithoutAWrite() {
        val connected = connectReady()
        val real = connected.state
        val ready = real.view.connection as SessionConnection.Ready
        val snapshot = ready.snapshot
        val widget = SettingWidget()
        val glanceId = AppWidgetId(430_431)
        val slotModel = "SoundcoreA3954"
        val failure = SessionFailure.Transport(
            stage = SessionIoStage.RECEIVE,
            failure = SessionTransportFailure.DISCONNECTED,
        )
        runBlocking {
            updateAppWidgetState(context, glanceId) { preferences ->
                preferences[SettingWidget.settingIdsKey(slotModel)] =
                    setOf("ambientSoundMode", "ldac", "batteryLevelLeft")
            }
        }

        val reconnectingView = SessionView(
            revision = real.view.revision + 100,
            generation = real.view.generation,
            connection = SessionConnection.Reconnecting(snapshot, failure),
        )
        val reconnecting = DeviceSessionState(
            sequence = real.sequence + 100,
            view = reconnectingView,
            sessionToken = real.sessionToken,
        )
        runBlocking { connected.presenter.present(reconnecting) }

        await("the reconnecting tile keeps the last confirmed value without a write") {
            val tile = DeviceTile.state.value
            tile?.snapshotRevision == reconnectingView.revision &&
                tile.enabled == snapshot.ldac?.enabled &&
                !tile.writable
        }
        val reconnectingTitle = getString(R.string.device_action_notification_reconnecting, "A3954")
        val reconnectingNotification = awaitDeviceNotification("the reconnecting notification") {
            notificationTitle(it) == reconnectingTitle
        }
        val reconnectingText = notificationText(reconnectingNotification)
        assertTrue(reconnectingText.contains(getString(R.string.session_status_reconnecting)))
        assertTrue(reconnectingText.contains(getString(failure.summaryRes())))
        assertEquals(
            "a recovering notification offers no preset buttons",
            listOf(getString(R.string.device_action_notification_disconnect)),
            reconnectingNotification.actions?.map { it.title.toString() }.orEmpty(),
        )
        val reconnectingSurface = reconnectingView.toSurface()
        val reconnectingRevision = DeviceSurfaceRevision(
            reconnecting.sequence,
            reconnecting.sessionToken,
            reconnectingView.revision,
        )
        assertTrue(
            "the recovering widget state is written",
            runBlocking { widget.updateState(context, glanceId, reconnectingSurface, reconnectingRevision) },
        )
        val reconnectingWidget = readWidgetState(widget, glanceId)
        assertEquals(MODULAR_CONNECTION_RECONNECTING, reconnectingWidget.connection)
        assertEquals(
            listOf("ambientSoundMode", "ldac", "batteryLevelLeft"),
            reconnectingWidget.rows.map { it.settingId() },
        )
        assertTrue(
            "a recovering widget keeps its last confirmed rows as read-only",
            reconnectingWidget.rows.isNotEmpty() && reconnectingWidget.rows.none { it is WidgetSetting.Editable },
        )
        assertEquals(
            "the read-only row keeps the confirmed value",
            (reconnectingWidget.rows.first() as WidgetSetting.ReadOnly).setting,
            (reconnectingSurface as DeviceSurface.Reconnecting).catalog
                .single { it.settingId == "ambientSoundMode" }.setting,
        )

        // A write against the recovering snapshot's revision must leave the confirmed session untouched.
        val attempted = runBlocking {
            connected.service.writeSetting(
                settingId = "ldac",
                value = Value.BoolValue(!requireNotNull(snapshot.ldac).enabled),
                snapshotRevision = reconnectingView.revision,
                sessionToken = requireNotNull(real.sessionToken),
            )
        }
        assertEquals(ModularWriteResult.Rejected(ModularRejection.STALE_REVISION), attempted)
        assertEquals(real.view.revision, connected.coordinator.sessionState.value.view.revision)

        val readOnlyView = SessionView(
            revision = real.view.revision + 101,
            generation = real.view.generation,
            connection = SessionConnection.ReadOnly(
                reason = SessionReadOnlyReason.UNKNOWN_IDENTITY,
                model = "A3954",
                lastConfirmed = snapshot,
            ),
        )
        runBlocking {
            connected.presenter.present(
                DeviceSessionState(
                    sequence = real.sequence + 101,
                    view = readOnlyView,
                    sessionToken = real.sessionToken,
                ),
            )
        }
        await("a read-only snapshot keeps the tile value and closes the write") {
            val tile = DeviceTile.state.value
            tile?.snapshotRevision == readOnlyView.revision && !tile.writable
        }
        val connectedTitle = getString(R.string.device_action_notification_connected, "A3954")
        val readOnlyNotification = awaitDeviceNotification("the read-only notification") {
            notificationTitle(it) == connectedTitle &&
                it.extras.getCharSequence(Notification.EXTRA_TEXT)?.toString().orEmpty().isNotBlank()
        }
        assertTrue(
            "a read-only snapshot still shows the confirmed mode value",
            notificationText(readOnlyNotification).contains(
                getString(
                    R.string.device_action_notification_mode,
                    getString(requireNotNull(snapshot.mode).summaryRes()),
                ),
            ),
        )
        val readOnlySurface = readOnlyView.toSurface()
        val readOnlyRevision = DeviceSurfaceRevision(
            real.sequence + 101,
            real.sessionToken,
            readOnlyView.revision,
        )
        assertTrue(
            "the read-only widget state is written",
            runBlocking { widget.updateState(context, glanceId, readOnlySurface, readOnlyRevision) },
        )
        val readOnlyWidget = readWidgetState(widget, glanceId)
        assertEquals(MODULAR_CONNECTION_READY, readOnlyWidget.connection)
        assertTrue(
            "a read-only snapshot keeps its rows without controls",
            readOnlyWidget.rows.isNotEmpty() && readOnlyWidget.rows.none { it is WidgetSetting.Editable },
        )

        // Restore the real shared revision through the presenter (same path the service uses).
        connected.presenter.refresh()
        await("the real confirmed surface state is presented again", uiTimeoutMillis()) {
            val tile = DeviceTile.state.value
            tile?.snapshotRevision == real.view.revision && tile.writable
        }
        awaitDeviceNotification("the confirmed notification is restored") {
            notificationTitle(it) == connectedTitle
        }
        runBlocking {
            updateAppWidgetState(context, glanceId) { preferences ->
                preferences.remove(SettingWidget.STATE_KEY)
                preferences.remove(SettingWidget.settingIdsKey(slotModel))
            }
        }
    }

    @Test
    fun settingsOpenTheVirtualDeviceAndRecreationKeepsItsSingleSubscription() {
        val entry = modularEntryPoint()
        val service = entry.modularDeviceService()
        val coordinator = entry.coordinator()
        val subscriptions = service.subscriptionCount
        val settings = hasContentDescription(getString(R.string.settings))
        waitForNode(settings)
        composeRule.onNode(settings).performClick()
        val demo = hasText(getString(R.string.demo_entry_title))
        waitForNode(hasScrollAction())
        composeRule.onNode(hasScrollAction()).performScrollToNode(demo)
        composeRule.onNode(demo).performScrollTo().performClick()
        try {
            val connection = hasText(getString(R.string.session_connection_label))
            waitForNode(connection)
            await("the demo connects to a virtual A3954") {
                val state = coordinator.sessionState.value
                state.view.connection is SessionConnection.Ready && state.snapshot()?.model == "A3954"
            }
            val ready = coordinator.sessionState.value
            assertEquals(null, coordinator.activeTargetAddress())
            assertEquals(subscriptions + 1, service.subscriptionCount)
            composeRule.activityRule.scenario.recreate()
            waitForNode(connection)
            composeRule.waitForIdle()
            assertEquals(ready.sessionToken, coordinator.sessionState.value.sessionToken)
            assertEquals(ready.sequence, coordinator.sessionState.value.sequence)
            assertEquals(subscriptions + 1, service.subscriptionCount)
        } finally {
            runBlocking { coordinator.disconnectSession() }
        }
    }

    @Test
    fun sessionSurvivesBackgroundAndActivityRecreationWithOneNotification() {
        val connected = connectReady()
        val initial = connected.state
        val initialToken = requireNotNull(initial.sessionToken)
        val service = connected.service
        val subscriptions = service.subscriptionCount
        val title = getString(R.string.device_action_notification_connected, "A3954")
        awaitDeviceNotification("the notification before background") {
            notificationTitle(it) == title
        }

        composeRule.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
        Thread.sleep(500)
        assertTrue("the foreground service keeps running in the background", DeviceService.isRunning.value)
        assertTrue(service.isOpen)
        assertEquals(
            "background does not add a subscription",
            subscriptions,
            service.subscriptionCount,
        )
        awaitDeviceNotification("the notification stays while the screen is stopped") {
            notificationTitle(it) == title
        }

        composeRule.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
        composeRule.waitForIdle()
        val resumed = awaitRootState(connected.viewModel) {
            it.view.connection is SessionConnection.Ready
        }
        assertEquals(initialToken, resumed.sessionToken)
        assertEquals(initial.sequence, resumed.sequence)
        assertEquals(subscriptions, service.subscriptionCount)

        composeRule.activityRule.scenario.recreate()
        val recreated = viewModel()
        val afterRecreation = awaitRootState(recreated) {
            it.view.connection is SessionConnection.Ready
        }
        assertEquals("recreation must not open a new session", initialToken, afterRecreation.sessionToken)
        assertEquals("recreation must not republish a state", initial.sequence, afterRecreation.sequence)
        assertEquals("recreation must not subscribe again", subscriptions, service.subscriptionCount)
        awaitDeviceNotification("the same single notification remains after recreation") {
            notificationTitle(it) == title
        }
        assertEquals(1, deviceNotifications().size)
    }

    private fun modularEntryPoint(): ModularSurfacesEntryPoint = EntryPointAccessors.fromApplication(
        composeRule.activity.applicationContext,
        ModularSurfacesEntryPoint::class.java,
    )

    private fun viewModel(): AppRootViewModel = ViewModelProvider(composeRule.activity)[AppRootViewModel::class.java]

    private fun connectReady(): Connected {
        selectSoundModeTiles()
        val entry = modularEntryPoint()
        val service = entry.modularDeviceService()
        val presenter = entry.presenter()
        presenter.ensureStarted()
        val subscriptionsBefore = service.subscriptionCount
        addAndConnectToDemoDevice(composeRule, modelName)
        val viewModel = viewModel()
        val state = awaitRootState(viewModel) { it.view.connection is SessionConnection.Ready }
        return Connected(
            viewModel = viewModel,
            state = state,
            service = service,
            coordinator = entry.coordinator(),
            presenter = presenter,
            subscriptionsBefore = subscriptionsBefore,
        )
    }

    private fun selectSoundModeTiles() {
        waitForNode(hasText(getString(R.string.sound_my_devices)))
        composeRule.runOnIdle {
            composeRule.activity.preferences.soundModesView = SoundModesView.Tiles
        }
    }

    private fun awaitRootState(
        viewModel: AppRootViewModel,
        timeoutMillis: Long = uiTimeoutMillis(),
        predicate: (DeviceSessionState) -> Boolean,
    ): DeviceSessionState {
        val deadline = System.nanoTime() + timeoutMillis * 1_000_000
        while (System.nanoTime() < deadline) {
            val state = viewModel.modularScreenState.value?.sessionState
            if (state != null && predicate(state)) return state
            Thread.sleep(20)
        }
        throw AssertionError(
            "the modular state did not reach the expected value: ${viewModel.modularScreenState.value}",
        )
    }

    private fun await(message: String, timeoutMillis: Long = uiTimeoutMillis(), condition: () -> Boolean) {
        val deadline = System.nanoTime() + timeoutMillis * 1_000_000
        while (System.nanoTime() < deadline) {
            if (condition()) return
            Thread.sleep(25)
        }
        throw AssertionError("timed out waiting for $message")
    }

    private fun waitForNode(matcher: SemanticsMatcher) {
        composeRule.waitUntil(uiTimeoutMillis()) {
            composeRule.onAllNodes(matcher).fetchSemanticsNodes().isNotEmpty()
        }
    }

    private fun deviceNotifications(): List<Notification> = notificationManager.activeNotifications
        .filter { it.notification.channelId == SystemNotificationChannels.deviceId(context) }
        .map { it.notification }

    private fun deviceNotificationPostTime(title: String): Long = notificationManager.activeNotifications
        .firstOrNull {
            it.notification.channelId == SystemNotificationChannels.deviceId(context) &&
                notificationTitle(it.notification) == title
        }
        ?.postTime ?: -1L

    private fun awaitDeviceNotification(description: String, predicate: (Notification) -> Boolean): Notification {
        var found: Notification? = null
        await(description) {
            found = deviceNotifications().firstOrNull(predicate)
            found != null
        }
        return requireNotNull(found)
    }

    private fun notificationTitle(notification: Notification): String =
        notification.extras.getCharSequence(Notification.EXTRA_TITLE)?.toString().orEmpty()

    private fun notificationText(notification: Notification): String =
        notification.extras.getCharSequence(Notification.EXTRA_TEXT)?.toString().orEmpty()

    private fun shell(command: String): String {
        val descriptor = InstrumentationRegistry.getInstrumentation().uiAutomation.executeShellCommand(command)
        return ParcelFileDescriptor.AutoCloseInputStream(descriptor).use { it.readBytes().decodeToString() }
    }

    private fun clearActionLog() {
        shell("logcat -c")
    }

    private fun awaitActionLog(fragment: String) {
        await("the receiver logged '$fragment'") {
            shell("logcat -d -s DeviceAction:I").contains(fragment)
        }
    }

    private fun disconnectAction(notification: Notification): android.app.PendingIntent {
        val label = getString(R.string.device_action_notification_disconnect)
        return requireNotNull(notification.actions?.firstOrNull { action -> action.title.toString() == label })
            .actionIntent
    }

    private fun readWidgetState(widget: SettingWidget, glanceId: AppWidgetId): SettingWidgetState.Modular {
        val preferences = runBlocking { widget.getAppWidgetState<Preferences>(context, glanceId) }
        val stored = requireNotNull(preferences[SettingWidget.STATE_KEY])
        return Json.decodeFromString<SettingWidgetState>(stored) as SettingWidgetState.Modular
    }

    private fun WidgetSetting.settingId(): String = when (this) {
        is WidgetSetting.Editable -> settingId
        is WidgetSetting.Information -> settingId
        is WidgetSetting.ReadOnly -> settingId
        is WidgetSetting.Blocked -> settingId
    }

    private companion object {
        val MAC_ADDRESS = Regex("([0-9A-Fa-f]{2}:){5}[0-9A-Fa-f]{2}")
    }
}

@EntryPoint
@InstallIn(SingletonComponent::class)
internal interface ModularSurfacesEntryPoint {
    fun modularDeviceService(): ModularDeviceService

    fun coordinator(): AutoConnectCoordinator

    fun presenter(): DeviceSurfacePresenter

    fun featuredSettingSlotDao(): FeaturedSettingSlotDao
}
