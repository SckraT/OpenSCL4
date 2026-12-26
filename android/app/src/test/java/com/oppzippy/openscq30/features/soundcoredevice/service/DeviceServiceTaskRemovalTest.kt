package com.oppzippy.openscq30.features.soundcoredevice.service

import android.app.Application
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.os.Looper
import androidx.lifecycle.ViewModelStore
import androidx.test.core.app.ApplicationProvider
import com.oppzippy.openscq30.android.IntentFactory
import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import com.oppzippy.openscq30.features.equalizer.storage.LegacyEqualizerProfileDao
import com.oppzippy.openscq30.features.modular.FakeModularSessions
import com.oppzippy.openscq30.features.modular.FakeStoredQuickPresetLibrary
import com.oppzippy.openscq30.features.modular.ModularDeviceService
import com.oppzippy.openscq30.features.modular.ModularPilotConnection
import com.oppzippy.openscq30.features.modular.ModularPilotSurfacePresenter
import com.oppzippy.openscq30.features.modular.SavedDevicesCatalog
import com.oppzippy.openscq30.features.phonelink.BluetoothAccess
import com.oppzippy.openscq30.features.phonelink.FakePhoneLinkMonitor
import com.oppzippy.openscq30.features.phonelink.PhoneLinkSignals
import com.oppzippy.openscq30.features.preferences.Preferences
import com.oppzippy.openscq30.features.soundcoredevice.ModularTargetResolver
import com.oppzippy.openscq30.features.soundcoredevice.RfcommServiceDiscovery
import com.oppzippy.openscq30.features.soundcoredevice.RfcommServiceDiscoverySource
import com.oppzippy.openscq30.features.statusnotification.storage.FeaturedSettingSlotDao
import com.oppzippy.openscq30.features.statusnotification.storage.QuickPresetSlotDao
import com.oppzippy.openscq30.features.whatsnew.Version2BreakingChangesMessage
import com.oppzippy.openscq30.lib.bindings.AndroidRfcommConnector
import com.oppzippy.openscq30.lib.bindings.AndroidRfcommLink
import com.oppzippy.openscq30.lib.bindings.ModularRfcommService
import com.oppzippy.openscq30.lib.bindings.ModularRfcommTarget
import com.oppzippy.openscq30.lib.bindings.OpenScq30Session
import com.oppzippy.openscq30.lib.wrapper.PairedDevice
import com.oppzippy.openscq30.ui.OpenSCQ30RootViewModel
import dagger.Lazy as DaggerLazy
import io.mockk.every
import io.mockk.mockk
import io.mockk.slot
import io.mockk.verify
import java.util.UUID
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.emptyFlow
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
 * The real [DeviceService] lifecycle and phone-link gate of scenario 14.
 *
 * Removing the task must close the session, close the RFCOMM socket through the session's connector, release
 * the subscription and stop the service. The service is not restarted through START_REDELIVER_INTENT: its
 * start command is START_NOT_STICKY and the task teardown stops it explicitly. While the process stays alive, a
 * new view model controls the same saved device after the teardown without forgetting it, and the service's
 * connected state follows the phone-link gate and asks for one fresh session per returned link.
 *
 * The fake session bridge mirrors the production bridge's close drop guard by calling the connector's
 * `closeSocket()`. The generated bindings and the real Android connector close are covered separately by
 * `ModularRfcommTransportTest`.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [33], application = Application::class)
class DeviceServiceTaskRemovalTest {
    private val address = "AA:BB:CC:DD:EE:01"
    private val serviceUuid: UUID = UUID.fromString("0cf12d31-fac3-4553-bd80-d6832e7d1202")
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
    private val bridges = FakeModularSessions()
    private val connector = FakeConnector()
    private lateinit var modularService: ModularDeviceService
    private lateinit var coordinator: AutoConnectCoordinator
    private lateinit var phoneLinkMonitor: FakePhoneLinkMonitor
    private lateinit var serviceController: ServiceController<DeviceService>
    private lateinit var deviceService: DeviceService

    @Before
    fun setUp() {
        modularService = ModularDeviceService(Dispatchers.Unconfined, bridges, { connector })
        coordinator = AutoConnectCoordinator(
            isAutoConnectEnabled = { true },
            session = modularService,
            scope = scope,
            targetResolver = ModularTargetResolver(
                { listOf(PairedDevice(address, "SoundcoreA3954", false)) },
                RfcommServiceDiscoverySource { RfcommServiceDiscovery.Discovered(listOf(serviceUuid)) },
            ),
            closedMode = { true },
        )
        phoneLinkMonitor = FakePhoneLinkMonitor(
            PhoneLinkSignals(
                access = BluetoothAccess.Ready,
                profileAddresses = setOf(address),
                aclAddresses = setOf(address),
            ),
        )
        deviceService = newDeviceService()
    }

    private fun newDeviceService(): DeviceService {
        serviceController = Robolectric.buildService(DeviceService::class.java)
        val service = serviceController.get()
        skipHiltInjection(service)
        attachContext(service, ApplicationProvider.getApplicationContext())
        service.legacySession = DaggerLazy { mockk<OpenScq30Session>(relaxed = true) }
        service.savedDevices = mockk<SavedDevicesCatalog>(relaxed = true)
        service.notificationBuilder = mockk(relaxed = true)
        service.quickPresetSlotDao = mockk<QuickPresetSlotDao>(relaxed = true)
        service.featuredSettingSlotDao = mockk<FeaturedSettingSlotDao>(relaxed = true)
        service.preferences = mockk<Preferences>(relaxed = true).also {
            every { it.modularSession } returns true
        }
        service.modularCoordinator = coordinator
        service.modularPilotSurfacePresenter = mockk<ModularPilotSurfacePresenter>(relaxed = true)
        service.phoneLinkMonitor = phoneLinkMonitor
        service.legacyGate = mockk<LegacyConnectionGate>(relaxed = true)
        serviceController.create()
        return service
    }

    @After
    fun tearDown() {
        scope.cancel()
    }

    @Test
    fun onTaskRemovedReleasesTheModularSocketAndStopsTheService() {
        val intent = Intent(ApplicationProvider.getApplicationContext(), DeviceService::class.java)
            .putExtra(DeviceService.INTENT_EXTRA_MAC_ADDRESS, address)

        val startResult = deviceService.onStartCommand(intent, 0, 1)
        shadowOf(Looper.getMainLooper()).idle()
        assertEquals(
            "the service never asks the system to redeliver its start intent",
            Service.START_NOT_STICKY,
            startResult,
        )
        assertEquals("the closed-mode selection opened exactly one modular attempt", 1, bridges.created.size)
        val bridge = bridges.last()
        bridge.emitReady()
        shadowOf(Looper.getMainLooper()).idle()
        assertTrue("the modular session owns one live subscription", bridge.activeRegistrations > 0)
        assertTrue(modularService.isOpen)
        assertTrue("the created service is running", DeviceService.isRunning.value)
        assertEquals("the service registered its phone-link monitor", 1, phoneLinkMonitor.startCount)

        deviceService.onTaskRemoved(null)
        shadowOf(Looper.getMainLooper()).idle()

        assertEquals("the task teardown closes the session", 1, bridge.closeCount)
        assertEquals(
            "the task teardown closes the RFCOMM socket through the session's connector",
            1,
            connector.closeCount,
        )
        assertEquals("the task teardown releases the subscription", 0, bridge.activeRegistrations)
        assertTrue("the registration was unsubscribed", bridge.registrationUnsubscribes >= 1)
        assertTrue(
            "the shared session is closed",
            coordinator.pilotState.value.view.connection is ModularPilotConnection.Closed,
        )
        assertTrue("the service stops itself", shadowOf(deviceService).isStoppedBySelf)
        assertFalse("the service is no longer running", DeviceService.isRunning.value)

        // Robolectric does not run onDestroy from stopSelf alone, so destroy the stopped service the
        // way the system does and check that its second connections.stop() is a no-op.
        serviceController.destroy()
        shadowOf(Looper.getMainLooper()).idle()
        assertEquals("onDestroy does not close the already-closed session again", 1, bridge.closeCount)
        assertEquals("onDestroy keeps the connector closed once", 1, connector.closeCount)
        assertEquals("onDestroy releases the phone-link monitor", 1, phoneLinkMonitor.stopCount)
    }

    @Test
    fun isConnectedFollowsThePhoneLinkGateAndReopensTheSessionOncePerLoss() {
        val intent = Intent(ApplicationProvider.getApplicationContext(), DeviceService::class.java)
            .putExtra(DeviceService.INTENT_EXTRA_MAC_ADDRESS, address)
        deviceService.onStartCommand(intent, 0, 1)
        shadowOf(Looper.getMainLooper()).idle()
        assertEquals("the closed-mode selection opened one modular session", 1, bridges.created.size)
        val first = bridges.last()
        first.emitReady()
        shadowOf(Looper.getMainLooper()).idle()
        assertTrue("a ready modular session owns the connected state", DeviceService.isConnected.value)

        // A confirmed physical loss blocks control immediately and does not reopen while it is physical.
        phoneLinkMonitor.signals.value = linkedSignals(disconnected = setOf(address))
        shadowOf(Looper.getMainLooper()).idle()
        assertFalse("a lost phone link is not connected", DeviceService.isConnected.value)
        assertEquals("a physical loss alone does not reopen the session", 1, bridges.created.size)

        // The link returns: the pre-loss Ready sequence is stale, so one fresh session is requested.
        phoneLinkMonitor.signals.value = linkedSignals()
        shadowOf(Looper.getMainLooper()).idle()
        shadowOf(Looper.getMainLooper()).idle()
        assertFalse("the pre-loss Ready stays unconfirmed", DeviceService.isConnected.value)
        assertEquals("the returned link requests one fresh session", 2, bridges.created.size)
        assertEquals("the replaced session is closed before the fresh one", 1, first.closeCount)

        // Further observations of the returned link do not request another reopen while waiting.
        phoneLinkMonitor.signals.value = linkedSignals(extraAcl = setOf("AA:BB:CC:DD:EE:99"))
        shadowOf(Looper.getMainLooper()).idle()
        assertEquals("the sync wait does not reopen again", 2, bridges.created.size)

        val second = bridges.last()
        second.emitReady()
        shadowOf(Looper.getMainLooper()).idle()
        assertTrue("a fresh confirmed Ready clears the gate", DeviceService.isConnected.value)

        // A second loss proves the recovery flag was reset by the cleared gate.
        phoneLinkMonitor.signals.value = linkedSignals(disconnected = setOf(address))
        shadowOf(Looper.getMainLooper()).idle()
        assertFalse("the second loss blocks control again", DeviceService.isConnected.value)
        phoneLinkMonitor.signals.value = linkedSignals()
        shadowOf(Looper.getMainLooper()).idle()
        shadowOf(Looper.getMainLooper()).idle()
        assertEquals("the second returned link requests its own fresh session", 3, bridges.created.size)
        assertEquals("the second stale session is closed", 1, second.closeCount)
    }

    @Test
    fun aNewViewModelReattachesToTheSameSavedDeviceAfterTaskRemovalWithoutForgetting() {
        val application = mockk<Application>(relaxed = true)
        val binding = slot<ServiceConnection>()
        val bound = mutableListOf<ServiceConnection>()
        val started = mutableListOf<Intent>()
        every { application.bindService(any(), capture(binding), any<Int>()) } answers {
            bound += binding.captured
            true
        }
        every { application.startForegroundService(any()) } answers {
            started += firstArg<Intent>()
            null
        }
        val intentFactory = mockk<IntentFactory>()
        every { intentFactory(any(), any()) } answers {
            Intent(ApplicationProvider.getApplicationContext(), DeviceService::class.java)
        }
        every { intentFactory(DeviceService.ACTION_DISCONNECT) } returns Intent(DeviceService.ACTION_DISCONNECT)

        val firstStore = ViewModelStore()
        val first = newRootViewModel(application, intentFactory)
        firstStore.put("root", first)
        try {
            first.selectDevice(address)
            shadowOf(Looper.getMainLooper()).idle()
            assertTrue("the first view model bound the running service", bound.isNotEmpty())
            assertEquals("the selection started the service once", 1, started.size)
            deviceService.onStartCommand(started.last(), 0, 1)
            shadowOf(Looper.getMainLooper()).idle()
            assertEquals(1, bridges.created.size)
            bridges.last().emitReady()
            shadowOf(Looper.getMainLooper()).idle()
            bound.last().onServiceConnected(null, deviceService.onBind(started.last()))
            shadowOf(Looper.getMainLooper()).idle()
            assertEquals(address, first.modularScreenState.value?.address)
            assertTrue(
                "the first view model controls the ready session",
                first.modularScreenState.value?.pilotState?.view?.connection is ModularPilotConnection.Ready,
            )

            deviceService.onTaskRemoved(null)
            shadowOf(Looper.getMainLooper()).idle()
            serviceController.destroy()
            shadowOf(Looper.getMainLooper()).idle()
            firstStore.clear()
            assertFalse("the task removal stopped the service", DeviceService.isRunning.value)

            val secondStore = ViewModelStore()
            val second = newRootViewModel(application, intentFactory)
            secondStore.put("root", second)
            try {
                val bindingsBeforeReopen = bound.size
                second.selectDevice(address)
                shadowOf(Looper.getMainLooper()).idle()
                assertEquals("the reopened selection started the service again", 2, started.size)
                assertTrue("the new view model bound the service", bound.size > bindingsBeforeReopen)

                val restarted = newDeviceService()
                restarted.onStartCommand(started.last(), 0, 1)
                shadowOf(Looper.getMainLooper()).idle()
                assertEquals("the same saved device opened a fresh session", 2, bridges.created.size)
                val reopenedBridge = bridges.last()
                assertEquals(address.lowercase(), reopenedBridge.openRealTargets.single().macAddress)
                reopenedBridge.emitReady()
                shadowOf(Looper.getMainLooper()).idle()
                bound.last().onServiceConnected(null, restarted.onBind(started.last()))
                shadowOf(Looper.getMainLooper()).idle()

                assertEquals(address, second.modularScreenState.value?.address)
                assertTrue(
                    "the new view model controls the reopened session",
                    second.modularScreenState.value?.pilotState?.view?.connection is ModularPilotConnection.Ready,
                )
                // No explicit disconnect or Forget/unpair path ran, yet the new view model controls the device.
                verify(exactly = 0) { application.stopService(any()) }
                verify(exactly = 0) { application.sendBroadcast(any()) }
                serviceController.destroy()
                shadowOf(Looper.getMainLooper()).idle()
            } finally {
                secondStore.clear()
            }
        } finally {
            firstStore.clear()
        }
    }

    private fun newRootViewModel(application: Application, intentFactory: IntentFactory): OpenSCQ30RootViewModel =
        OpenSCQ30RootViewModel(
            session = DaggerLazy { mockk<OpenScq30Session>(relaxed = true) },
            application = application,
            intentFactory = intentFactory,
            quickPresetSlotDao = mockk<QuickPresetSlotDao>(relaxed = true),
            featuredSettingSlotDao = mockk<FeaturedSettingSlotDao>(relaxed = true),
            legacyEqualizerProfileDao = mockk<LegacyEqualizerProfileDao>(relaxed = true).also {
                every { it.all() } returns emptyFlow()
            },
            preferences = mockk<Preferences>(relaxed = true).also {
                every { it.modularSession } returns true
            },
            phoneLinkMonitor = phoneLinkMonitor,
            modularDeviceService = modularService,
            modularCoordinator = coordinator,
            modularPilotSurfacePresenter = mockk<ModularPilotSurfacePresenter>(relaxed = true),
            storedPresets = FakeStoredQuickPresetLibrary(),
            version2BreakingChangesMessage = mockk<Version2BreakingChangesMessage>(relaxed = true),
        )

    private fun linkedSignals(disconnected: Set<String> = emptySet(), extraAcl: Set<String> = emptySet()) =
        PhoneLinkSignals(
            access = BluetoothAccess.Ready,
            profileAddresses = setOf(address),
            aclAddresses = setOf(address) + extraAcl,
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

    private class FakeConnector : AndroidRfcommConnector {
        var closeCount = 0
            private set

        override suspend fun open(target: ModularRfcommTarget, link: AndroidRfcommLink): ModularRfcommService =
            error("the fake bridge does not open a platform socket")

        override suspend fun write(data: ByteArray) = error("the fake bridge does not write")

        override fun closeSocket() {
            closeCount++
        }
    }
}
