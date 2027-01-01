package io.github.sckrat.openscl4.features.soundcoredevice.service

import android.app.Application
import android.app.Notification
import android.app.Service
import android.content.Context
import android.content.Intent
import android.os.Looper
import androidx.core.app.NotificationCompat
import androidx.test.core.app.ApplicationProvider
import io.github.sckrat.openscl4.R
import io.github.sckrat.openscl4.features.autoconnect.AutoConnectCoordinator
import io.github.sckrat.openscl4.features.modular.DISCONNECTED_FAILURE
import io.github.sckrat.openscl4.features.modular.DeviceActionProcess
import io.github.sckrat.openscl4.features.modular.DeviceActionReceiver
import io.github.sckrat.openscl4.features.modular.DeviceSessionState
import io.github.sckrat.openscl4.features.modular.DeviceSurface
import io.github.sckrat.openscl4.features.modular.DeviceSurfacePresenter
import io.github.sckrat.openscl4.features.modular.DeviceSurfaceRevision
import io.github.sckrat.openscl4.features.modular.ModularDeviceNotification
import io.github.sckrat.openscl4.features.modular.ModularSessionToken
import io.github.sckrat.openscl4.features.modular.closedView
import io.github.sckrat.openscl4.features.modular.failedView
import io.github.sckrat.openscl4.features.modular.readyView
import io.github.sckrat.openscl4.features.modular.snapshot
import io.github.sckrat.openscl4.features.modular.toSessionView
import io.github.sckrat.openscl4.features.phonelink.BluetoothAccess
import io.github.sckrat.openscl4.features.phonelink.FakePhoneLinkMonitor
import io.github.sckrat.openscl4.features.phonelink.PhoneLinkSignals
import io.github.sckrat.openscl4.features.phonelink.canonicalMacAddress
import io.mockk.every
import io.mockk.mockk
import io.mockk.verify
import java.time.Duration
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.android.controller.ServiceController
import org.robolectric.annotation.Config

/**
 * The foreground notification reads this owner's phone-link gate.
 *
 * In the returned-link window (blocked + needsFreshSync) the coordinator can still publish the
 * pre-loss Ready revision; the notification surface must be read-only there like the presenter, the
 * root view model and the demo screen, even though the raw monitor no longer reports a physical loss.
 * The shared notification builder offers its configured quick-preset slots only on a writable Ready
 * surface, so the read-only surface drops them from the built notification.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [33], application = Application::class)
class DeviceServiceForegroundNotificationTest {
    private val address = "AA:BB:CC:DD:EE:01"
    private val state = MutableStateFlow(
        DeviceSessionState(
            sequence = 7L,
            view = readyView(revision = 3uL, generation = 1uL).toSessionView(),
            sessionToken = ModularSessionToken(1L),
        ),
    )
    private val phoneLinkMonitor = FakePhoneLinkMonitor(
        PhoneLinkSignals(
            access = BluetoothAccess.Ready,
            profileAddresses = setOf(address),
            aclAddresses = setOf(address),
        ),
    )
    private lateinit var serviceController: ServiceController<DeviceService>
    private lateinit var deviceService: DeviceService

    @Before
    fun setUp() {
        val coordinator = mockk<AutoConnectCoordinator>(relaxed = true) {
            every { sessionState } returns state
            every { activeTargetAddress() } returns address
            every { requestServiceStart(any(), any(), null, null, any()) } answers {
                lastArg<(Boolean) -> Boolean>()(true)
            }
        }
        serviceController = Robolectric.buildService(DeviceService::class.java)
        deviceService = serviceController.get()
        skipHiltInjection(deviceService)
        attachContext(deviceService, ApplicationProvider.getApplicationContext())
        deviceService.modularCoordinator = coordinator
        deviceService.deviceSurfacePresenter = mockk<DeviceSurfacePresenter>(relaxed = true)
        deviceService.phoneLinkMonitor = phoneLinkMonitor
        serviceController.create()
    }

    @After
    fun tearDown() {
        serviceController.destroy()
        shadowOf(Looper.getMainLooper()).idle()
    }

    @Test
    fun aLegacyWidgetStartCannotClaimOrOpenADevice() {
        val intent = Intent(ApplicationProvider.getApplicationContext(), DeviceService::class.java)
            .putExtra(DeviceService.INTENT_EXTRA_MAC_ADDRESS, address)
        deviceService.onStartCommand(intent, 0, 1)
        shadowOf(Looper.getMainLooper()).idle()
        verify(exactly = 0) { deviceService.modularCoordinator.requestServiceStart(any(), any(), any(), any(), any()) }
        assertEquals(null, deviceService.modularTargetAddress.value)
        assertFalse(DeviceService.isRunning.value)
        assertTrue(shadowOf(deviceService).isForegroundStopped)
    }

    @Test
    fun aFreshDisconnectedWidgetStartIsAdmittedButAnOldProjectionCannotReplaceIt() {
        state.value = DeviceSessionState(sequence = 4L, view = closedView(1uL).toSessionView())
        val context = ApplicationProvider.getApplicationContext<Application>()
        every {
            deviceService.modularCoordinator.requestServiceStart(address.lowercase(), false, null, 4L, any())
        } answers
            {
                lastArg<(Boolean) -> Boolean>()(true)
            }
        val fresh = Intent(context, DeviceService::class.java)
            .putExtra(DeviceService.INTENT_EXTRA_MAC_ADDRESS, address)
            .also { DeviceService.stampSelectionStart(it, DeviceStartSource.WIDGET, DeviceActionProcess.id, 4L) }
        deviceService.onStartCommand(fresh, 0, 1)
        shadowOf(Looper.getMainLooper()).idle()
        assertEquals(canonicalMacAddress(address), deviceService.modularTargetAddress.value)
        state.value = DeviceSessionState(
            sequence = 5L,
            view = readyView(revision = 3uL, generation = 1uL).toSessionView(),
            sessionToken = ModularSessionToken(1L),
        )
        val oldAddress = "AA:BB:CC:DD:EE:02"
        val unstamped = Intent(context, DeviceService::class.java)
            .putExtra(DeviceService.INTENT_EXTRA_MAC_ADDRESS, oldAddress)
        val previousProcess = Intent(context, DeviceService::class.java)
            .putExtra(DeviceService.INTENT_EXTRA_MAC_ADDRESS, oldAddress)
            .also { DeviceService.stampSelectionStart(it, DeviceStartSource.WIDGET, "previous-process", 5L) }
        val previousProjection = Intent(context, DeviceService::class.java)
            .putExtra(DeviceService.INTENT_EXTRA_MAC_ADDRESS, oldAddress)
            .also { DeviceService.stampSelectionStart(it, DeviceStartSource.WIDGET, DeviceActionProcess.id, 4L) }
        listOf(unstamped, previousProcess, previousProjection).forEachIndexed { index, stale ->
            deviceService.onStartCommand(stale, 0, index + 2)
        }
        shadowOf(Looper.getMainLooper()).idle()
        verify(exactly = 1) { deviceService.modularCoordinator.requestServiceStart(any(), any(), any(), any(), any()) }
        assertEquals(canonicalMacAddress(address), deviceService.modularTargetAddress.value)
        assertTrue(DeviceService.isRunning.value)
        assertFalse(shadowOf(deviceService).isForegroundStopped)
    }

    @Test
    @Config(qualifiers = "ru")
    fun theForegroundStartupPlaceholderUsesTheAppLanguageBeforeTheFirstRevision() {
        val context = ApplicationProvider.getApplicationContext<Application>()
        state.value = DeviceSessionState(sequence = 1L, view = closedView(1uL).toSessionView())
        val intent = Intent(context, DeviceService::class.java)
            .putExtra(DeviceService.INTENT_EXTRA_MAC_ADDRESS, address)
            .also { DeviceService.stampSelectionStart(it, DeviceStartSource.APP) }

        deviceService.onStartCommand(intent, 0, 1)

        val notification = shadowOf(deviceService).lastForegroundNotification
        assertEquals(
            "Подключение: Устройство",
            notification.extras.getCharSequence(Notification.EXTRA_TITLE)?.toString(),
        )
        assertEquals("Подключение…", notification.extras.getCharSequence(Notification.EXTRA_TEXT)?.toString())
        assertEquals(listOf("Отключить"), notificationActionTitles(notification))
    }

    @Test
    fun aRefusedDuplicateForegroundStartUsesTheLatestStartIdOnMain() {
        state.value = DeviceSessionState(sequence = 1L, view = closedView(1uL).toSessionView())
        val replies = mutableListOf<(Boolean) -> Boolean>()
        every { deviceService.modularCoordinator.requestServiceStart(any(), any(), null, null, any()) } answers {
            replies += lastArg<(Boolean) -> Boolean>()
        }
        val intent = Intent(ApplicationProvider.getApplicationContext(), DeviceService::class.java)
            .putExtra(DeviceService.INTENT_EXTRA_MAC_ADDRESS, address)
            .putExtra(DeviceService.INTENT_EXTRA_FROM_SYSTEM_EVENT, true)
            .also { DeviceService.stampSelectionStart(it, DeviceStartSource.AUTO_CONNECT) }

        deviceService.onStartCommand(intent, 0, 7)
        shadowOf(Looper.getMainLooper()).idle()
        deviceService.onStartCommand(intent, 0, 8)
        shadowOf(Looper.getMainLooper()).idle()
        assertEquals(1, replies.size)
        runBlocking(Dispatchers.Default) { replies.single()(false) }

        val service = shadowOf(deviceService)
        assertFalse(service.isStoppedBySelf)
        shadowOf(Looper.getMainLooper()).idle()
        assertEquals(8, service.stopSelfResultId)
        assertTrue(service.isForegroundStopped)
        assertFalse(DeviceService.isRunning.value)
    }

    @Test
    fun aDelayedManualStartRestoresTheRunningSignalOfTheSameBoundService() {
        val context = ApplicationProvider.getApplicationContext<Application>()
        val intent = Intent(context, DeviceService::class.java)
            .putExtra(DeviceService.INTENT_EXTRA_MAC_ADDRESS, address)
            .also { DeviceService.stampSelectionStart(it, DeviceStartSource.APP) }
        val mainLooper = shadowOf(Looper.getMainLooper())
        deviceService.onStartCommand(intent, 0, 1)
        deviceService.onBind(intent)
        mainLooper.idle()
        val selection = requireNotNull(DeviceService.modularSelectionForSurfaceDisconnect())

        state.value = DeviceSessionState(sequence = 8L, view = closedView(4uL).toSessionView())
        DeviceActionReceiver().stopClosedModeService(context, 8L, selection)
        mainLooper.idleFor(Duration.ofSeconds(20))
        assertFalse(DeviceService.isRunning.value)

        deviceService.onStartCommand(intent, 0, 2)
        mainLooper.idle()

        assertTrue("the same service instance publishes that it is running again", DeviceService.isRunning.value)
        assertEquals(canonicalMacAddress(address), deviceService.modularTargetAddress.value)
        verify(exactly = 2) { deviceService.modularCoordinator.requestServiceStart(any(), false, null, null, any()) }
    }

    @Test
    fun modularForegroundNotificationIsReadOnlyWhileTheReturnedLinkNeedsAFreshSync() {
        val intent = Intent(ApplicationProvider.getApplicationContext(), DeviceService::class.java)
            .putExtra(DeviceService.INTENT_EXTRA_MAC_ADDRESS, address)
            .also { DeviceService.stampSelectionStart(it, DeviceStartSource.APP) }

        deviceService.onStartCommand(intent, 0, 1)
        shadowOf(Looper.getMainLooper()).idle()
        val linked = deviceService.modularForegroundSurface(state.value)
        assertTrue(
            "a confirmed Ready on a linked phone is a writable notification surface",
            linked is DeviceSurface.Ready && linked.writable,
        )

        // The monitor publishes an explicit physical loss, then the returned link. The coordinator
        // still shows the pre-loss session, so the owner's gate is blocked + needsFreshSync.
        phoneLinkMonitor.signals.value = linkedSignals(disconnected = setOf(address))
        shadowOf(Looper.getMainLooper()).idle()
        phoneLinkMonitor.signals.value = linkedSignals()
        shadowOf(Looper.getMainLooper()).idle()
        assertFalse("the returned link waits for a fresh synchronization", DeviceService.isConnected.value)

        state.value = state.value.copy(sequence = 8L, view = state.value.view.copy(revision = 4L))
        shadowOf(Looper.getMainLooper()).idle()
        assertFalse("a local revision does not restore the connected status", DeviceService.isConnected.value)

        deviceService.onStartCommand(intent, 0, 1)
        shadowOf(Looper.getMainLooper()).idle()
        val whileWaiting = deviceService.modularForegroundSurface(state.value)
        assertTrue(whileWaiting is DeviceSurface.Ready)
        assertFalse(
            "the foreground notification surface must not stay writable while a fresh sync is pending",
            (whileWaiting as DeviceSurface.Ready).writable,
        )

        val context = ApplicationProvider.getApplicationContext<Application>()
        val revision = DeviceSurfaceRevision(
            state.value.sequence,
            state.value.sessionToken,
            state.value.view.revision,
        )
        val content = ModularDeviceNotification.Content(
            quickPresets = listOf(
                VersionedQuickPresetNotificationSlot(slotIndex = 0, name = "Quick preset slot", revision = 1L),
            ),
        )
        val disconnectAction = context.getString(R.string.device_action_notification_disconnect)
        assertEquals(
            "a writable surface keeps the configured quick-preset slot in the notification",
            listOf(disconnectAction, "Quick preset slot"),
            notificationActionTitles(ModularDeviceNotification.build(context, linked, revision, content)),
        )
        assertEquals(
            "the read-only surface drops the configured quick-preset slot from the notification",
            listOf(disconnectAction),
            notificationActionTitles(ModularDeviceNotification.build(context, whileWaiting, revision, content)),
        )

        state.value = DeviceSessionState(
            sequence = 9L,
            view = readyView(revision = 1uL, generation = 2uL).toSessionView(),
            sessionToken = ModularSessionToken(2L),
        )
        shadowOf(Looper.getMainLooper()).idle()
        assertTrue("a new Ready session restores the connected status", DeviceService.isConnected.value)
        assertTrue((deviceService.modularForegroundSurface(state.value) as DeviceSurface.Ready).writable)
    }

    @Test
    fun audioProfileReturnLeavesReopeningToTheCoordinatorAndDoesNotOfferRetry() {
        val context = ApplicationProvider.getApplicationContext<Application>()
        val intent = Intent(context, DeviceService::class.java)
            .putExtra(DeviceService.INTENT_EXTRA_MAC_ADDRESS, address)
            .also { DeviceService.stampSelectionStart(it, DeviceStartSource.APP) }
        deviceService.onStartCommand(intent, 0, 1)
        shadowOf(Looper.getMainLooper()).idle()

        val canonical = canonicalMacAddress(address)
        val lossEpochs = mapOf(canonical to 1L)
        phoneLinkMonitor.signals.value = linkedSignals().copy(
            profileAddresses = emptySet(),
            audioDisconnectedAddresses = setOf(canonical),
            audioLossEpochs = lossEpochs,
        )
        state.value = state.value.copy(
            sequence = 8L,
            view = failedView(4uL, DISCONNECTED_FAILURE, snapshot()).toSessionView(),
            awaitingAudioProfile = true,
        )
        shadowOf(Looper.getMainLooper()).idle()

        val paused = deviceService.modularForegroundSurface(state.value)
        val revision = DeviceSurfaceRevision(
            state.value.sequence,
            state.value.sessionToken,
            state.value.view.revision,
        )
        assertEquals(
            listOf(context.getString(R.string.device_action_notification_disconnect)),
            notificationActionTitles(ModularDeviceNotification.build(context, paused, revision)),
        )

        // The service sees the audio profile return before the coordinator publishes its new attempt.
        phoneLinkMonitor.signals.value = linkedSignals().copy(audioLossEpochs = lossEpochs)
        shadowOf(Looper.getMainLooper()).idle()
        assertFalse(DeviceService.isConnected.value)
        verify(exactly = 0) { deviceService.modularCoordinator.requestSessionReopen(any(), any()) }

        state.value = DeviceSessionState(
            sequence = 9L,
            view = readyView(revision = 1uL, generation = 2uL).toSessionView(),
            sessionToken = ModularSessionToken(2L),
        )
        shadowOf(Looper.getMainLooper()).idle()
        assertTrue(DeviceService.isConnected.value)
        verify(exactly = 0) { deviceService.modularCoordinator.requestSessionReopen(any(), any()) }
    }

    private fun notificationActionTitles(notification: Notification?): List<String> {
        val built = notification ?: error("the active surface must produce a notification")
        return List(NotificationCompat.getActionCount(built)) { index ->
            NotificationCompat.getAction(built, index)?.title?.toString().orEmpty()
        }
    }

    private fun linkedSignals(disconnected: Set<String> = emptySet()) = PhoneLinkSignals(
        access = BluetoothAccess.Ready,
        profileAddresses = setOf(address),
        aclAddresses = setOf(address),
        disconnectedAddresses = disconnected,
    )

    private fun skipHiltInjection(service: DeviceService) {
        var type: Class<*>? = service.javaClass
        while (type != null) {
            val field = type.declaredFields.firstOrNull { it.name == "injected" }
            if (field != null) {
                field.isAccessible = true
                field.setBoolean(service, true)
                return
            }
            type = type.superclass
        }
        error("Service has no Hilt injected flag")
    }

    private fun attachContext(service: Service, context: Context) {
        var type: Class<*>? = service.javaClass
        while (type != null) {
            val field = type.declaredFields.firstOrNull { it.name == "mBase" }
            if (field != null) {
                field.isAccessible = true
                field.set(service, context)
                return
            }
            type = type.superclass
        }
        error("Service has no base context field")
    }
}
