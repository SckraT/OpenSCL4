package com.oppzippy.openscq30.ui

import com.oppzippy.openscq30.features.modular.ModularPilotConnection
import com.oppzippy.openscq30.features.modular.ModularPilotState
import com.oppzippy.openscq30.features.modular.ModularPilotView
import com.oppzippy.openscq30.features.soundcoredevice.service.DeviceService
import com.oppzippy.openscq30.test.MainDispatcherRule
import io.mockk.every
import io.mockk.impl.annotations.MockK
import io.mockk.junit4.MockKRule
import io.mockk.verify
import junit.framework.TestCase.assertEquals
import kotlin.time.Duration.Companion.milliseconds
import kotlinx.coroutines.FlowPreview
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.timeout
import kotlinx.coroutines.test.runTest
import org.junit.Before
import org.junit.Rule
import org.junit.Test

@OptIn(FlowPreview::class)
class DeviceServiceConnectionTest {
    @get:Rule
    val mockkRule = MockKRule(this)

    @get:Rule
    val mainDispatcherRule = MainDispatcherRule()

    @MockK
    lateinit var binder: DeviceService.MyBinder

    @MockK
    lateinit var service: DeviceService

    private lateinit var modularPilotStateFlow: MutableStateFlow<ModularPilotState>
    private lateinit var modularTargetAddressFlow: MutableStateFlow<String?>

    @Before
    fun setUp() {
        modularPilotStateFlow = MutableStateFlow(
            ModularPilotState(
                sequence = 0,
                view = ModularPilotView(0, 0, ModularPilotConnection.Closed),
            ),
        )
        modularTargetAddressFlow = MutableStateFlow(null)
        every { service.modularPilotState } returns modularPilotStateFlow
        every { service.modularTargetAddress } returns modularTargetAddressFlow
    }

    @Test
    fun startsDisconnected() {
        val connection = DeviceServiceConnection()
        assertEquals(null, connection.modularTargetAddressFlow.value)
        assertEquals(null, connection.modularPilotStateFlow.value)
    }

    @Test
    fun closingBindingStopsFollowingServiceWithoutStoppingService() = runTest {
        val connection = DeviceServiceConnection()
        every { binder.getService() } returns service
        connection.onServiceConnected(null, binder)
        modularTargetAddressFlow.value = "first"

        connection.close()
        modularTargetAddressFlow.value = "second"

        assertEquals(null, connection.modularTargetAddressFlow.value)
        assertEquals(null, connection.modularPilotStateFlow.value)
        verify(exactly = 0) { service.stopSelf() }
    }

    @Test
    fun reconnectingBindingCancelsCollectorOfPreviousService() = runTest {
        val connection = DeviceServiceConnection()
        every { binder.getService() } returns service
        connection.onServiceConnected(null, binder)
        val previousFlow = modularTargetAddressFlow
        modularTargetAddressFlow = MutableStateFlow("new")
        every { service.modularTargetAddress } returns modularTargetAddressFlow

        connection.onServiceConnected(null, binder)
        previousFlow.value = "stale"

        assertEquals("new", connection.modularTargetAddressFlow.value)
        connection.close()
    }

    @Test
    fun bindingFailuresNotifyOwnerAndReleaseCollectors() = runTest {
        var lostBindings = 0
        val connection = DeviceServiceConnection { lostBindings += 1 }
        every { binder.getService() } returns service
        connection.onServiceConnected(null, binder)

        connection.onBindingDied(null)
        modularTargetAddressFlow.value = "stale"
        assertEquals(null, connection.modularTargetAddressFlow.value)
        assertEquals(null, connection.modularPilotStateFlow.value)
        assertEquals(1, lostBindings)

        connection.onNullBinding(null)
        assertEquals(2, lostBindings)
    }

    @Test
    fun mirrorsTheServiceModularStateAndClearsItWhenTheBindingCloses() = runTest {
        val connection = DeviceServiceConnection()
        every { binder.getService() } returns service
        connection.onServiceConnected(null, binder)
        val ready = ModularPilotState(
            sequence = 4,
            view = ModularPilotView(3, 1, ModularPilotConnection.Connecting),
        )
        modularTargetAddressFlow.value = "device"

        modularPilotStateFlow.value = ready

        connection.modularPilotStateFlow.timeout(10.milliseconds).first { it?.sequence == 4L }
        connection.modularTargetAddressFlow.timeout(10.milliseconds).first { it == "device" }
        connection.close()
        assertEquals(null, connection.modularPilotStateFlow.value)
        assertEquals(null, connection.modularTargetAddressFlow.value)
    }
}
