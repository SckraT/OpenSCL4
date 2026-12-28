package com.oppzippy.openscq30.features.soundcoredevice.service

import android.app.Application
import android.app.Notification
import android.app.Service
import android.content.Context
import android.content.Intent
import android.os.Looper
import androidx.core.app.NotificationCompat
import androidx.test.core.app.ApplicationProvider
import com.oppzippy.openscq30.R
import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import com.oppzippy.openscq30.features.modular.DISCONNECTED_FAILURE
import com.oppzippy.openscq30.features.modular.ModularDeviceNotification
import com.oppzippy.openscq30.features.modular.ModularPilotState
import com.oppzippy.openscq30.features.modular.ModularPilotSurface
import com.oppzippy.openscq30.features.modular.ModularPilotSurfacePresenter
import com.oppzippy.openscq30.features.modular.ModularPilotSurfaceRevision
import com.oppzippy.openscq30.features.modular.ModularSessionToken
import com.oppzippy.openscq30.features.modular.SavedDevicesCatalog
import com.oppzippy.openscq30.features.modular.failedView
import com.oppzippy.openscq30.features.modular.readyView
import com.oppzippy.openscq30.features.modular.snapshot
import com.oppzippy.openscq30.features.modular.toPilotView
import com.oppzippy.openscq30.features.phonelink.BluetoothAccess
import com.oppzippy.openscq30.features.phonelink.FakePhoneLinkMonitor
import com.oppzippy.openscq30.features.phonelink.PhoneLinkSignals
import com.oppzippy.openscq30.features.phonelink.canonicalMacAddress
import com.oppzippy.openscq30.features.preferences.Preferences
import com.oppzippy.openscq30.features.statusnotification.storage.FeaturedSettingSlotDao
import com.oppzippy.openscq30.features.statusnotification.storage.QuickPresetSlotDao
import com.oppzippy.openscq30.lib.bindings.OpenScq30Session
import dagger.Lazy as DaggerLazy
import io.mockk.every
import io.mockk.mockk
import io.mockk.verify
import kotlinx.coroutines.flow.MutableStateFlow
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
 * The foreground notification of the closed-mode service reads this owner's phone-link gate.
 *
 * In the returned-link window (blocked + needsFreshSync) the coordinator can still publish the
 * pre-loss Ready revision; the notification surface must be read-only there like the presenter, the
 * root view model and the pilot screen, even though the raw monitor no longer reports a physical loss.
 * The shared notification builder offers its configured quick-preset slots only on a writable Ready
 * surface, so the read-only surface drops them from the built notification.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [33], application = Application::class)
class DeviceServiceForegroundNotificationTest {
    private val address = "AA:BB:CC:DD:EE:01"
    private val state = MutableStateFlow(
        ModularPilotState(
            sequence = 7L,
            view = readyView(revision = 3uL, generation = 1uL).toPilotView(),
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
            every { pilotState } returns state
            every { activeTargetAddress() } returns address
            every { canOpenSavedDevice(any(), any()) } returns true
        }
        serviceController = Robolectric.buildService(DeviceService::class.java)
        deviceService = serviceController.get()
        skipHiltInjection(deviceService)
        attachContext(deviceService, ApplicationProvider.getApplicationContext())
        deviceService.legacySession = DaggerLazy { mockk<OpenScq30Session>(relaxed = true) }
        deviceService.savedDevices = mockk<SavedDevicesCatalog>(relaxed = true)
        deviceService.notificationBuilder = mockk(relaxed = true)
        deviceService.quickPresetSlotDao = mockk<QuickPresetSlotDao>(relaxed = true)
        deviceService.featuredSettingSlotDao = mockk<FeaturedSettingSlotDao>(relaxed = true)
        deviceService.preferences = mockk<Preferences>(relaxed = true) {
            every { modularSession } returns true
        }
        deviceService.modularCoordinator = coordinator
        deviceService.modularPilotSurfacePresenter = mockk<ModularPilotSurfacePresenter>(relaxed = true)
        deviceService.phoneLinkMonitor = phoneLinkMonitor
        deviceService.legacyGate = mockk<LegacyConnectionGate>(relaxed = true)
        serviceController.create()
    }

    @After
    fun tearDown() {
        serviceController.destroy()
        shadowOf(Looper.getMainLooper()).idle()
    }

    @Test
    fun modularForegroundNotificationIsReadOnlyWhileTheReturnedLinkNeedsAFreshSync() {
        val intent = Intent(ApplicationProvider.getApplicationContext(), DeviceService::class.java)
            .putExtra(DeviceService.INTENT_EXTRA_MAC_ADDRESS, address)

        deviceService.onStartCommand(intent, 0, 1)
        shadowOf(Looper.getMainLooper()).idle()
        val linked = deviceService.modularForegroundSurface(state.value)
        assertTrue(
            "a confirmed Ready on a linked phone is a writable notification surface",
            linked is ModularPilotSurface.Ready && linked.writable,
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
        assertTrue(whileWaiting is ModularPilotSurface.Ready)
        assertFalse(
            "the foreground notification surface must not stay writable while a fresh sync is pending",
            (whileWaiting as ModularPilotSurface.Ready).writable,
        )

        val context = ApplicationProvider.getApplicationContext<Application>()
        val revision = ModularPilotSurfaceRevision(
            state.value.sequence,
            state.value.sessionToken,
            state.value.view.revision,
        )
        val content = ModularDeviceNotification.Content(
            quickPresets = listOf(
                VersionedQuickPresetNotificationSlot(slotIndex = 0, name = "Quick preset slot", revision = 1L),
            ),
        )
        val disconnectAction = context.getString(R.string.modular_pilot_notification_disconnect)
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

        state.value = ModularPilotState(
            sequence = 9L,
            view = readyView(revision = 1uL, generation = 2uL).toPilotView(),
            sessionToken = ModularSessionToken(2L),
        )
        shadowOf(Looper.getMainLooper()).idle()
        assertTrue("a new Ready session restores the connected status", DeviceService.isConnected.value)
        assertTrue((deviceService.modularForegroundSurface(state.value) as ModularPilotSurface.Ready).writable)
    }

    @Test
    fun audioProfileReturnLeavesReopeningToTheCoordinatorAndDoesNotOfferRetry() {
        val context = ApplicationProvider.getApplicationContext<Application>()
        val intent = Intent(context, DeviceService::class.java)
            .putExtra(DeviceService.INTENT_EXTRA_MAC_ADDRESS, address)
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
            view = failedView(4uL, DISCONNECTED_FAILURE, snapshot()).toPilotView(),
            awaitingAudioProfile = true,
        )
        shadowOf(Looper.getMainLooper()).idle()

        val paused = deviceService.modularForegroundSurface(state.value)
        val revision = ModularPilotSurfaceRevision(
            state.value.sequence,
            state.value.sessionToken,
            state.value.view.revision,
        )
        assertEquals(
            listOf(context.getString(R.string.modular_pilot_notification_disconnect)),
            notificationActionTitles(ModularDeviceNotification.build(context, paused, revision)),
        )

        // The service sees the audio profile return before the coordinator publishes its new attempt.
        phoneLinkMonitor.signals.value = linkedSignals().copy(audioLossEpochs = lossEpochs)
        shadowOf(Looper.getMainLooper()).idle()
        assertFalse(DeviceService.isConnected.value)
        verify(exactly = 0) { deviceService.modularCoordinator.requestSessionReopen(any(), any()) }

        state.value = ModularPilotState(
            sequence = 9L,
            view = readyView(revision = 1uL, generation = 2uL).toPilotView(),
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
