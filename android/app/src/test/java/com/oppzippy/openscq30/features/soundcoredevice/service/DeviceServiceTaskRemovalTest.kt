package com.oppzippy.openscq30.features.soundcoredevice.service

import android.app.Application
import android.app.Service
import android.content.Context
import android.content.Intent
import android.os.Looper
import androidx.test.core.app.ApplicationProvider
import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import com.oppzippy.openscq30.features.modular.FakeModularSessions
import com.oppzippy.openscq30.features.modular.ModularDeviceService
import com.oppzippy.openscq30.features.modular.ModularPilotConnection
import com.oppzippy.openscq30.features.modular.ModularPilotSurfacePresenter
import com.oppzippy.openscq30.features.phonelink.BluetoothAccess
import com.oppzippy.openscq30.features.phonelink.FakePhoneLinkMonitor
import com.oppzippy.openscq30.features.phonelink.PhoneLinkSignals
import com.oppzippy.openscq30.features.preferences.Preferences
import com.oppzippy.openscq30.features.soundcoredevice.ModularTargetResolver
import com.oppzippy.openscq30.features.soundcoredevice.RfcommServiceDiscovery
import com.oppzippy.openscq30.features.soundcoredevice.RfcommServiceDiscoverySource
import com.oppzippy.openscq30.lib.bindings.AndroidRfcommConnector
import com.oppzippy.openscq30.lib.bindings.AndroidRfcommLink
import com.oppzippy.openscq30.lib.bindings.ModularRfcommService
import com.oppzippy.openscq30.lib.bindings.ModularRfcommTarget
import com.oppzippy.openscq30.lib.wrapper.PairedDevice
import io.mockk.every
import io.mockk.mockk
import java.util.UUID
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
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
import org.robolectric.annotation.Config

/**
 * The real [DeviceService.onTaskRemoved] teardown of scenario 14.
 *
 * Removing the task must release the modular socket and its subscription and close the session, then
 * stop the service. The service is not restarted through START_REDELIVER_INTENT: its start command is
 * START_NOT_STICKY and the task teardown stops it explicitly.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [33], application = Application::class)
class DeviceServiceTaskRemovalTest {
    private val address = "AA:BB:CC:DD:EE:01"
    private val serviceUuid: UUID = UUID.fromString("0cf12d31-fac3-4553-bd80-d6832e7d1202")
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
    private val bridges = FakeModularSessions()
    private lateinit var modularService: ModularDeviceService
    private lateinit var coordinator: AutoConnectCoordinator
    private lateinit var deviceService: DeviceService

    @Before
    fun setUp() {
        modularService = ModularDeviceService(Dispatchers.Unconfined, bridges, { FakeConnector() })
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
        deviceService = Robolectric.buildService(DeviceService::class.java).get()
        attachContext(deviceService, ApplicationProvider.getApplicationContext())
        deviceService.preferences = mockk<Preferences>(relaxed = true).also {
            every { it.modularSession } returns true
        }
        deviceService.modularCoordinator = coordinator
        deviceService.modularPilotSurfacePresenter = mockk<ModularPilotSurfacePresenter>(relaxed = true)
        deviceService.phoneLinkMonitor = FakePhoneLinkMonitor(
            PhoneLinkSignals(
                access = BluetoothAccess.Ready,
                profileAddresses = setOf(address),
                aclAddresses = setOf(address),
            ),
        )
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

        deviceService.onTaskRemoved(null)
        shadowOf(Looper.getMainLooper()).idle()

        assertEquals("the task teardown closes the RFCOMM socket", 1, bridge.closeCount)
        assertEquals("the task teardown releases the subscription", 0, bridge.activeRegistrations)
        assertTrue("the registration was unsubscribed", bridge.registrationUnsubscribes >= 1)
        assertTrue(
            "the shared session is closed",
            coordinator.pilotState.value.view.connection is ModularPilotConnection.Closed,
        )
        assertTrue("the service stops itself", shadowOf(deviceService).isStoppedBySelf)
        assertFalse("the service is no longer running", DeviceService.isRunning.value)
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
        override suspend fun open(target: ModularRfcommTarget, link: AndroidRfcommLink): ModularRfcommService =
            error("the fake bridge does not open a platform socket")

        override suspend fun write(data: ByteArray) = error("the fake bridge does not write")

        override fun closeSocket() = Unit
    }
}
