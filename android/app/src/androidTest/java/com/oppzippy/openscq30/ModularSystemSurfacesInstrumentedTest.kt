package com.oppzippy.openscq30

import android.app.Notification
import android.app.NotificationManager
import android.content.Context
import android.os.ParcelFileDescriptor
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasText
import androidx.datastore.preferences.core.Preferences
import androidx.glance.appwidget.AppWidgetId
import androidx.glance.appwidget.state.getAppWidgetState
import androidx.glance.appwidget.state.updateAppWidgetState
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ViewModelProvider
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.rule.GrantPermissionRule
import com.oppzippy.openscq30.actions.addAndConnectToDemoDevice
import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import com.oppzippy.openscq30.features.autoconnect.DisconnectOutcome
import com.oppzippy.openscq30.features.modular.ModularDeviceService
import com.oppzippy.openscq30.features.modular.ModularPilotActionReceiver
import com.oppzippy.openscq30.features.modular.ModularPilotConnection
import com.oppzippy.openscq30.features.modular.ModularPilotFailure
import com.oppzippy.openscq30.features.modular.ModularPilotIoStage
import com.oppzippy.openscq30.features.modular.ModularPilotMode
import com.oppzippy.openscq30.features.modular.ModularPilotReadOnlyReason
import com.oppzippy.openscq30.features.modular.ModularPilotState
import com.oppzippy.openscq30.features.modular.ModularPilotSurface
import com.oppzippy.openscq30.features.modular.ModularPilotSurfacePresenter
import com.oppzippy.openscq30.features.modular.ModularPilotSurfaceRevision
import com.oppzippy.openscq30.features.modular.ModularPilotTile
import com.oppzippy.openscq30.features.modular.ModularPilotTransportFailure
import com.oppzippy.openscq30.features.modular.ModularPilotView
import com.oppzippy.openscq30.features.modular.ModularSessionToken
import com.oppzippy.openscq30.features.modular.snapshot
import com.oppzippy.openscq30.features.modular.summaryRes
import com.oppzippy.openscq30.features.modular.toSurface
import com.oppzippy.openscq30.features.preferences.SoundModesView
import com.oppzippy.openscq30.features.soundcoredevice.service.ConnectionStatus
import com.oppzippy.openscq30.features.soundcoredevice.service.DeviceService
import com.oppzippy.openscq30.features.statusnotification.storage.FeaturedSettingSlot
import com.oppzippy.openscq30.features.statusnotification.storage.FeaturedSettingSlotDao
import com.oppzippy.openscq30.lib.bindings.ModularRejection
import com.oppzippy.openscq30.lib.bindings.ModularWriteResult
import com.oppzippy.openscq30.lib.bindings.translateDeviceModel
import com.oppzippy.openscq30.lib.bindings.translateSettingId
import com.oppzippy.openscq30.lib.bindings.translateValue
import com.oppzippy.openscq30.lib.wrapper.PairedDevice
import com.oppzippy.openscq30.lib.wrapper.Setting
import com.oppzippy.openscq30.lib.wrapper.Value
import com.oppzippy.openscq30.lib.wrapper.toValue
import com.oppzippy.openscq30.ui.OpenSCQ30RootViewModel
import com.oppzippy.openscq30.widget.MODULAR_CONNECTION_READY
import com.oppzippy.openscq30.widget.MODULAR_CONNECTION_RECONNECTING
import com.oppzippy.openscq30.widget.SettingWidget
import com.oppzippy.openscq30.widget.SettingWidgetState
import com.oppzippy.openscq30.widget.WidgetSetting
import com.oppzippy.openscq30.widget.widgetConfigurationSource
import dagger.hilt.EntryPoint
import dagger.hilt.InstallIn
import dagger.hilt.android.EntryPointAccessors
import dagger.hilt.android.testing.HiltAndroidTest
import dagger.hilt.components.SingletonComponent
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
 * System surfaces (#430) on the emulator: the closed-mode foreground notification, its action
 * contract, the Glance widget state/configuration, the LDAC tile state and the lifecycle of the
 * foreground service. The assertions run against the real Android service and the virtual A3954
 * demo of the shared modular session; no transport failure is injected here (Reconnecting/ReadOnly
 * are exercised through the real presenter and Android sink with a synthetic projection).
 */
@HiltAndroidTest
class ModularSystemSurfacesInstrumentedTest : OpenSCQ30RootTestBase() {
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
        val viewModel: OpenSCQ30RootViewModel,
        val state: ModularPilotState,
        val service: ModularDeviceService,
        val coordinator: AutoConnectCoordinator,
        val presenter: ModularPilotSurfacePresenter,
        val subscriptionsBefore: Long,
    )

    @After
    fun restoreLegacyDefault() {
        val activity = composeRule.activity
        val viewModel = ViewModelProvider(activity)[OpenSCQ30RootViewModel::class.java]
        composeRule.runOnIdle {
            viewModel.stopDeviceService()
            activity.preferences.modularSession = false
        }
        await("the closed-mode service and session stop after the test") {
            !DeviceService.isRunning.value && !modularEntryPoint().modularDeviceService().isOpen
        }
        composeRule.runOnIdle { activity.preferences.modularSession = false }
    }

    @Test
    fun closedModeForegroundNotificationUsesTheSharedSnapshotAndOnePublisher() {
        val connected = connectReady()
        val snapshot = requireNotNull(connected.state.snapshot())
        val address = connected.viewModel.modularScreenState.value?.address
            ?: error("the closed-mode selection has no saved address")
        assertTrue(DeviceService.isRunning.value)
        assertTrue(connected.service.isOpen)

        val title = getString(R.string.modular_pilot_notification_connected, "A3954")
        val notification = awaitDeviceNotification("the closed-mode device notification") {
            notificationTitle(it) == title
        }
        val postTimeBefore = deviceNotificationPostTime(title)
        assertNotEquals(
            "the legacy builder must not publish in closed mode",
            "Awaiting Connection",
            notificationTitle(notification),
        )
        val text = notificationText(notification)
        val modeLine = getString(
            R.string.modular_pilot_notification_mode,
            getString(requireNotNull(snapshot.mode).summaryRes()),
        )
        assertTrue("the notification carries the confirmed mode: $text", text.contains(modeLine))
        snapshot.ldac?.let { ldac ->
            val ldacLine = getString(
                R.string.modular_pilot_notification_ldac,
                getString(if (ldac.enabled) R.string.modular_pilot_ldac_on else R.string.modular_pilot_ldac_off),
            )
            assertTrue("the notification carries the confirmed LDAC flag: $text", text.contains(ldacLine))
        }
        assertEquals("the closed mode has one notification on the device channel", 1, deviceNotifications().size)
        assertEquals(DeviceService.NOTIFICATION_CHANNEL_ID, notification.channelId)
        assertEquals(
            "the channel is the shared modular device channel",
            getString(R.string.modular_pilot_notification_channel),
            notificationManager.getNotificationChannel(DeviceService.NOTIFICATION_CHANNEL_ID)?.name,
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
            connected.viewModel.setModularSettingValues(listOf("ambientSoundMode" to Value.StringValue("Normal")))
        }
        val normal = awaitRootState(connected.viewModel) {
            it.sequence > before.sequence && it.snapshot()?.mode == ModularPilotMode.NORMAL
        }
        val normalLine = getString(
            R.string.modular_pilot_notification_mode,
            getString(ModularPilotMode.NORMAL.summaryRes()),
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
    fun notificationActionsRequireTheCurrentSequenceAndViewRevisionAndDisconnectStopsTheService() {
        val connected = connectReady()
        val title = getString(R.string.modular_pilot_notification_connected, "A3954")
        val address = connected.viewModel.modularScreenState.value?.address
            ?: error("the closed-mode selection has no saved address")
        val initial = connected.state
        val initialNotification = awaitDeviceNotification("initial notification for the action test") {
            notificationTitle(it) == title
        }
        val staleDisconnect = disconnectAction(initialNotification)
        val initialNotifications = deviceNotifications().size

        // A confirmed mode write publishes a new surface revision, so the captured action is stale.
        composeRule.runOnIdle {
            connected.viewModel.setModularSettingValues(listOf("ambientSoundMode" to Value.StringValue("Normal")))
        }
        val normal = awaitRootState(connected.viewModel) {
            it.sequence > initial.sequence && it.snapshot()?.mode == ModularPilotMode.NORMAL
        }
        awaitDeviceNotification("the notification is replaced for the new revision") {
            notificationTitle(it) == title &&
                notificationText(it).contains(
                    getString(
                        R.string.modular_pilot_notification_mode,
                        getString(ModularPilotMode.NORMAL.summaryRes()),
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
        awaitActionLog("ignored a stale pilot action: STALE_REVISION")
        assertTrue("a stale sequence action must not close the session", connected.service.isOpen)
        assertTrue(DeviceService.isRunning.value)
        assertTrue(connected.coordinator.pilotState.value.view.connection is ModularPilotConnection.Ready)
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
        val current = connected.coordinator.pilotState.value
        clearActionLog()
        context.sendBroadcast(
            ModularPilotActionReceiver.disconnectIntent(
                context,
                current.sequence,
                current.sessionToken?.generation,
                current.view.revision - 1,
            ),
        )
        awaitActionLog("ignored a stale pilot action: STALE_REVISION")
        assertTrue("a stale viewRevision action must not close the session", connected.service.isOpen)
        assertTrue(connected.coordinator.pilotState.value.view.connection is ModularPilotConnection.Ready)
        assertEquals(connected.subscriptionsBefore + 1, connected.service.subscriptionCount)

        // A matching sequence/revision with another session generation is refused too.
        val now = connected.coordinator.pilotState.value
        clearActionLog()
        context.sendBroadcast(
            ModularPilotActionReceiver.disconnectIntent(
                context,
                now.sequence,
                requireNotNull(now.sessionToken).generation + 1,
                now.view.revision,
            ),
        )
        awaitActionLog("ignored a stale pilot action: STALE_SESSION")
        assertTrue("another session token must not close the session", connected.service.isOpen)
        assertTrue(connected.coordinator.pilotState.value.view.connection is ModularPilotConnection.Ready)
        assertEquals(
            DisconnectOutcome.STALE_SESSION,
            runBlocking {
                connected.coordinator.disconnectSession(
                    expectedSession = ModularSessionToken(requireNotNull(now.sessionToken).generation + 1),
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
                        R.string.modular_pilot_notification_mode,
                        getString(ModularPilotMode.NORMAL.summaryRes()),
                    ),
                )
        }
        disconnectAction(fresh).send()
        await("the current Disconnect action closes the session and stops the service", uiTimeoutMillis()) {
            !connected.service.isOpen &&
                !DeviceService.isRunning.value &&
                connected.coordinator.pilotState.value.view.connection is ModularPilotConnection.Closed
        }
        await("the device notification is removed after disconnect") { deviceNotifications().isEmpty() }

        // Selecting the saved device again (the standard retry path) starts a fresh session and service.
        val subscriptionsAfterClose = connected.service.subscriptionCount
        composeRule.runOnIdle { connected.viewModel.selectDevice(address) }
        val reopened = awaitRootState(connected.viewModel) {
            it.sequence > normal.sequence && it.view.connection is ModularPilotConnection.Ready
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
            val beforeRevision = ModularPilotSurfaceRevision(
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
            assertEquals(before.view.revision, state.viewRevision)
            assertEquals(before.sessionToken?.generation, state.sessionTokenGeneration)
            assertEquals(
                listOf("ambientSoundMode", "ldac", "batteryLevelLeft"),
                state.rows.map { row -> row.settingId() },
            )
            val ambientRow = state.rows.first { row -> row.settingId() == "ambientSoundMode" }
            assertTrue(
                "the configured mode row is editable on a confirmed snapshot",
                ambientRow is WidgetSetting.Editable,
            )
            val beforeReady = beforeSurface as ModularPilotSurface.Ready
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

            // The configuration screen's source is the same modular snapshot, not a legacy connection.
            val source = widgetConfigurationSource(
                ConnectionStatus.Disconnected,
                connected.coordinator.pilotState.value,
                legacyOwnsSurfaces = false,
            )
            assertNotNull("the configuration source is available in closed mode", source)
            assertEquals(slotModel, source?.modelKey)
            val configuredIds = source?.categories.orEmpty().flatMap { it.second }.toSet()
            assertTrue("ambientSoundMode", "ambientSoundMode" in configuredIds)
            assertTrue("ldac", "ldac" in configuredIds)
            assertTrue("batteryLevelLeft", "batteryLevelLeft" in configuredIds)

            // A widget control sends its write action with sequence, token and viewRevision.
            context.sendBroadcast(
                ModularPilotActionReceiver.settingIntent(
                    context,
                    state.sequence,
                    state.sessionTokenGeneration,
                    state.viewRevision,
                    "ambientSoundMode",
                    Value.StringValue("Normal"),
                ),
            )
            val normal = awaitRootState(connected.viewModel) {
                it.sequence > before.sequence && it.snapshot()?.mode == ModularPilotMode.NORMAL
            }
            assertTrue(normal.view.revision > before.view.revision)

            val afterSurface = normal.view.toSurface()
            val afterRevision = ModularPilotSurfaceRevision(
                normal.sequence,
                normal.sessionToken,
                normal.view.revision,
            )
            assertTrue(runBlocking { widget.updateState(context, glanceId, afterSurface, afterRevision) })
            val updated = readWidgetState(widget, glanceId)
            assertEquals(normal.sequence, updated.sequence)
            assertEquals(normal.view.revision, updated.viewRevision)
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
    fun closedToLegacyHandoverKeepsTheLiveServiceBoundAndShowsTheLegacyConnection() {
        val connected = connectReady()
        val activity = composeRule.activity
        val viewModel = connected.viewModel
        val secondModel = "SoundcoreA3062"
        val secondAddress = runBlocking { activity.session.listDemoDevices(secondModel).first().macAddress }
        runBlocking {
            if (activity.session.pairedDevices().none { it.macAddress.equals(secondAddress, ignoreCase = true) }) {
                activity.session.pair(PairedDevice(secondAddress, secondModel, true))
            }
        }
        try {
            composeRule.runOnIdle { activity.preferences.modularSession = false }

            // The same live DeviceService releases the modular session and then connects the legacy path.
            composeRule.runOnIdle { viewModel.selectDevice(secondAddress) }

            await("the legacy connection takes over the same service") {
                val status = viewModel.connectionStatusFlow.value
                status is ConnectionStatus.Connected && status.macAddress == secondAddress
            }
            await("the modular session is released") { !connected.service.isOpen }
            await("the legacy settings manager is visible") { viewModel.deviceSettingsManager.value != null }
            assertTrue("the handover must not stop the live service", DeviceService.isRunning.value)
            assertNull("the modular screen is released", viewModel.modularScreenState.value)
        } finally {
            runBlocking {
                if (activity.session.pairedDevices().any { it.macAddress.equals(secondAddress, ignoreCase = true) }) {
                    activity.session.unpair(secondAddress)
                }
            }
        }
    }

    @Test
    fun ldacTileStateAndWriteUseTheSessionRevisionAndRefuseStaleSnapshots() {
        val connected = connectReady()
        val initial = connected.state
        await("the LDAC tile state follows the shared snapshot") {
            ModularPilotTile.state.value?.viewRevision == initial.view.revision
        }
        val tile = requireNotNull(ModularPilotTile.state.value)
        val initialLdac = requireNotNull(initial.snapshot()?.ldac).enabled
        assertEquals(initialLdac, tile.enabled)
        assertTrue(tile.writable)
        assertEquals(initial.sessionToken?.generation, tile.sessionToken?.generation)
        assertEquals(initial.view.revision, tile.viewRevision)

        val token = requireNotNull(tile.sessionToken)
        val changed = runBlocking {
            connected.service.writeSetting(
                settingId = "ldac",
                value = Value.BoolValue(!initialLdac),
                expectedRevision = tile.viewRevision,
                expectedSession = token,
            )
        }
        assertTrue("the LDAC write is confirmed: $changed", changed is ModularWriteResult.Applied)
        val toggled = awaitRootState(connected.viewModel) {
            it.view.revision > initial.view.revision && it.snapshot()?.ldac?.enabled == !initialLdac
        }
        await("the tile state follows the confirmed LDAC flag") {
            ModularPilotTile.state.value?.enabled == !initialLdac &&
                ModularPilotTile.state.value?.viewRevision == toggled.view.revision
        }

        val stale = runBlocking {
            connected.service.writeSetting(
                settingId = "ldac",
                value = Value.BoolValue(initialLdac),
                expectedRevision = tile.viewRevision,
                expectedSession = token,
            )
        }
        assertEquals(ModularWriteResult.Rejected(ModularRejection.STALE_REVISION), stale)
        assertEquals(!initialLdac, connected.coordinator.pilotState.value.snapshot()?.ldac?.enabled)

        // Restore the confirmed initial value through the same revision-bound tile write.
        val freshTile = requireNotNull(ModularPilotTile.state.value)
        val restored = runBlocking {
            connected.service.writeSetting(
                settingId = "ldac",
                value = Value.BoolValue(initialLdac),
                expectedRevision = freshTile.viewRevision,
                expectedSession = requireNotNull(freshTile.sessionToken),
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
        val ready = real.view.connection as ModularPilotConnection.Ready
        val snapshot = ready.snapshot
        val widget = SettingWidget()
        val glanceId = AppWidgetId(430_431)
        val slotModel = "SoundcoreA3954"
        val failure = ModularPilotFailure.Transport(
            stage = ModularPilotIoStage.RECEIVE,
            failure = ModularPilotTransportFailure.DISCONNECTED,
        )
        runBlocking {
            updateAppWidgetState(context, glanceId) { preferences ->
                preferences[SettingWidget.settingIdsKey(slotModel)] =
                    setOf("ambientSoundMode", "ldac", "batteryLevelLeft")
            }
        }

        val reconnectingView = ModularPilotView(
            revision = real.view.revision + 100,
            generation = real.view.generation,
            connection = ModularPilotConnection.Reconnecting(snapshot, failure),
        )
        val reconnecting = ModularPilotState(
            sequence = real.sequence + 100,
            view = reconnectingView,
            sessionToken = real.sessionToken,
        )
        runBlocking { connected.presenter.present(reconnecting) }

        await("the reconnecting tile keeps the last confirmed value without a write") {
            val tile = ModularPilotTile.state.value
            tile?.viewRevision == reconnectingView.revision &&
                tile.enabled == snapshot.ldac?.enabled &&
                !tile.writable
        }
        val reconnectingTitle = getString(R.string.modular_pilot_notification_reconnecting, "A3954")
        val reconnectingNotification = awaitDeviceNotification("the reconnecting notification") {
            notificationTitle(it) == reconnectingTitle
        }
        val reconnectingText = notificationText(reconnectingNotification)
        assertTrue(reconnectingText.contains(getString(R.string.modular_pilot_status_reconnecting)))
        assertTrue(reconnectingText.contains(getString(failure.summaryRes())))
        assertEquals(
            "a recovering notification offers no preset buttons",
            listOf(getString(R.string.modular_pilot_notification_disconnect)),
            reconnectingNotification.actions?.map { it.title.toString() }.orEmpty(),
        )
        val reconnectingSurface = reconnectingView.toSurface()
        val reconnectingRevision = ModularPilotSurfaceRevision(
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
            (reconnectingSurface as ModularPilotSurface.Reconnecting).catalog
                .single { it.settingId == "ambientSoundMode" }.setting,
        )

        // A write against the recovering snapshot's revision must leave the confirmed session untouched.
        val attempted = runBlocking {
            connected.service.writeSetting(
                settingId = "ldac",
                value = Value.BoolValue(!requireNotNull(snapshot.ldac).enabled),
                expectedRevision = reconnectingView.revision,
                expectedSession = requireNotNull(real.sessionToken),
            )
        }
        assertEquals(ModularWriteResult.Rejected(ModularRejection.STALE_REVISION), attempted)
        assertEquals(real.view.revision, connected.coordinator.pilotState.value.view.revision)

        val readOnlyView = ModularPilotView(
            revision = real.view.revision + 101,
            generation = real.view.generation,
            connection = ModularPilotConnection.ReadOnly(
                reason = ModularPilotReadOnlyReason.UNKNOWN_IDENTITY,
                model = "A3954",
                lastConfirmed = snapshot,
            ),
        )
        runBlocking {
            connected.presenter.present(
                ModularPilotState(
                    sequence = real.sequence + 101,
                    view = readOnlyView,
                    sessionToken = real.sessionToken,
                ),
            )
        }
        await("a read-only snapshot keeps the tile value and closes the write") {
            val tile = ModularPilotTile.state.value
            tile?.viewRevision == readOnlyView.revision && !tile.writable
        }
        val connectedTitle = getString(R.string.modular_pilot_notification_connected, "A3954")
        val readOnlyNotification = awaitDeviceNotification("the read-only notification") {
            notificationTitle(it) == connectedTitle &&
                it.extras.getCharSequence(Notification.EXTRA_TEXT)?.toString().orEmpty().isNotBlank()
        }
        assertTrue(
            "a read-only snapshot still shows the confirmed mode value",
            notificationText(readOnlyNotification).contains(
                getString(
                    R.string.modular_pilot_notification_mode,
                    getString(requireNotNull(snapshot.mode).summaryRes()),
                ),
            ),
        )
        val readOnlySurface = readOnlyView.toSurface()
        val readOnlyRevision = ModularPilotSurfaceRevision(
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
            val tile = ModularPilotTile.state.value
            tile?.viewRevision == real.view.revision && tile.writable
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
    fun closedModeSessionSurvivesBackgroundAndActivityRecreationWithOneNotification() {
        val connected = connectReady()
        val initial = connected.state
        val initialToken = requireNotNull(initial.sessionToken)
        val service = connected.service
        val subscriptions = service.subscriptionCount
        val title = getString(R.string.modular_pilot_notification_connected, "A3954")
        awaitDeviceNotification("the closed-mode notification before background") {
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
            it.view.connection is ModularPilotConnection.Ready
        }
        assertEquals(initialToken, resumed.sessionToken)
        assertEquals(initial.sequence, resumed.sequence)
        assertEquals(subscriptions, service.subscriptionCount)

        composeRule.activityRule.scenario.recreate()
        val recreated = viewModel()
        val afterRecreation = awaitRootState(recreated) {
            it.view.connection is ModularPilotConnection.Ready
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

    private fun viewModel(): OpenSCQ30RootViewModel =
        ViewModelProvider(composeRule.activity)[OpenSCQ30RootViewModel::class.java]

    private fun connectReady(): Connected {
        enableClosedMode()
        val entry = modularEntryPoint()
        val service = entry.modularDeviceService()
        val presenter = entry.presenter()
        presenter.ensureStarted()
        val subscriptionsBefore = service.subscriptionCount
        addAndConnectToDemoDevice(composeRule, modelName)
        val viewModel = viewModel()
        val state = awaitRootState(viewModel) { it.view.connection is ModularPilotConnection.Ready }
        return Connected(
            viewModel = viewModel,
            state = state,
            service = service,
            coordinator = entry.coordinator(),
            presenter = presenter,
            subscriptionsBefore = subscriptionsBefore,
        )
    }

    private fun enableClosedMode() {
        waitForNode(hasText(getString(R.string.sound_my_devices)))
        composeRule.runOnIdle {
            composeRule.activity.preferences.modularSession = true
            composeRule.activity.preferences.soundModesView = SoundModesView.Tiles
        }
        composeRule.waitUntil(uiTimeoutMillis()) {
            composeRule.activity.preferences.modularSession &&
                composeRule.activity.preferences.soundModesView == SoundModesView.Tiles
        }
    }

    private fun awaitRootState(
        viewModel: OpenSCQ30RootViewModel,
        timeoutMillis: Long = uiTimeoutMillis(),
        predicate: (ModularPilotState) -> Boolean,
    ): ModularPilotState {
        val deadline = System.nanoTime() + timeoutMillis * 1_000_000
        while (System.nanoTime() < deadline) {
            val state = viewModel.modularScreenState.value?.pilotState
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
        .filter { it.notification.channelId == DeviceService.NOTIFICATION_CHANNEL_ID }
        .map { it.notification }

    private fun deviceNotificationPostTime(title: String): Long = notificationManager.activeNotifications
        .firstOrNull {
            it.notification.channelId == DeviceService.NOTIFICATION_CHANNEL_ID &&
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
            shell("logcat -d -s ModularPilotAction:I").contains(fragment)
        }
    }

    private fun disconnectAction(notification: Notification): android.app.PendingIntent {
        val label = getString(R.string.modular_pilot_notification_disconnect)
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

    fun presenter(): ModularPilotSurfacePresenter

    fun featuredSettingSlotDao(): FeaturedSettingSlotDao
}
