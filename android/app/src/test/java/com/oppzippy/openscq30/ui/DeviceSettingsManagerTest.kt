package com.oppzippy.openscq30.ui

import android.content.Intent
import com.oppzippy.openscq30.OpenSCQ30Application
import com.oppzippy.openscq30.android.IntentFactory
import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import com.oppzippy.openscq30.features.equalizer.storage.LegacyEqualizerProfileDao
import com.oppzippy.openscq30.features.modular.FakeStoredQuickPresetLibrary
import com.oppzippy.openscq30.features.modular.ModularDeviceService
import com.oppzippy.openscq30.features.modular.ModularPilotConnection
import com.oppzippy.openscq30.features.modular.ModularPilotState
import com.oppzippy.openscq30.features.modular.ModularPilotSurfacePresenter
import com.oppzippy.openscq30.features.modular.ModularPilotView
import com.oppzippy.openscq30.features.phonelink.PhoneLinkMonitor
import com.oppzippy.openscq30.features.phonelink.PhoneLinkSignals
import com.oppzippy.openscq30.features.preferences.Preferences
import com.oppzippy.openscq30.features.soundcoredevice.service.DeviceService
import com.oppzippy.openscq30.lib.bindings.OpenScq30Session
import com.oppzippy.openscq30.lib.wrapper.ConnectionDescriptor
import com.oppzippy.openscq30.test.MainDispatcherRule
import dagger.Lazy as DaggerLazy
import io.mockk.coEvery
import io.mockk.every
import io.mockk.impl.annotations.MockK
import io.mockk.impl.annotations.RelaxedMockK
import io.mockk.junit4.MockKRule
import io.mockk.mockk
import io.mockk.verify
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.emptyFlow
import org.junit.Rule
import org.junit.Test

class DeviceSettingsManagerTest {
    @get:Rule
    val mockkRule = MockKRule(this)

    @get:Rule
    val mainDispatcherRule = MainDispatcherRule()

    @RelaxedMockK
    lateinit var application: OpenSCQ30Application

    @MockK
    lateinit var intentFactory: IntentFactory

    @Test
    fun startsServiceWhenSelectingDevice() {
        val mockIntent: Intent = mockk(relaxed = true)
        every { intentFactory(any(), any()) } returns mockIntent

        val session = mockk<OpenScq30Session>().apply {
            coEvery { listDemoDevices(any()) } returns listOf(ConnectionDescriptor("Test", "00:00:00:00:00:00"))
        }
        val viewModel = OpenSCQ30RootViewModel(
            session = DaggerLazy { session },
            quickPresetSlotDao = mockk(relaxed = true),
            legacyEqualizerProfileDao = mockk<LegacyEqualizerProfileDao>(relaxed = true).also {
                every { it.all() } returns emptyFlow()
            },
            featuredSettingSlotDao = mockk(relaxed = true),
            intentFactory = intentFactory,
            application = application,
            preferences = preferences(),
            phoneLinkMonitor = phoneLinkMonitor(),
            modularDeviceService = mockk<ModularDeviceService>(relaxed = true),
            modularCoordinator = coordinator(),
            modularPilotSurfacePresenter = mockk<ModularPilotSurfacePresenter>(relaxed = true),
            storedPresets = FakeStoredQuickPresetLibrary(),
            version2BreakingChangesMessage = mockk(),
        )

        viewModel.selectDevice("00:00:00:00:00:00")
        verify { mockIntent.putExtra(DeviceService.INTENT_EXTRA_MAC_ADDRESS, "00:00:00:00:00:00") }
        verify(exactly = 1) { application.startForegroundService(mockIntent) }
        verify(atMost = 2) { application.bindService(mockIntent, any(), any() as Int) }
    }

    @Test
    fun stopsServiceWhenDeselectingDevice() {
        val disconnectIntent = mockk<Intent>(relaxed = true)
        every { intentFactory(DeviceService.ACTION_DISCONNECT) } returns disconnectIntent
        every { intentFactory(application, DeviceService::class.java) } returns mockk()

        val viewModel = OpenSCQ30RootViewModel(
            session = DaggerLazy { mockk(relaxed = true) },
            quickPresetSlotDao = mockk(relaxed = true),
            legacyEqualizerProfileDao = mockk<LegacyEqualizerProfileDao>(relaxed = true).also {
                every { it.all() } returns emptyFlow()
            },
            featuredSettingSlotDao = mockk(relaxed = true),
            intentFactory = intentFactory,
            application = application,
            preferences = preferences(),
            phoneLinkMonitor = phoneLinkMonitor(),
            modularDeviceService = mockk<ModularDeviceService>(relaxed = true),
            modularCoordinator = coordinator(),
            modularPilotSurfacePresenter = mockk<ModularPilotSurfacePresenter>(relaxed = true),
            storedPresets = FakeStoredQuickPresetLibrary(),
            version2BreakingChangesMessage = mockk(),
        )
        viewModel.stopDeviceService()
        verify(exactly = 1) { disconnectIntent.setPackage(application.packageName) }
        verify(exactly = 1) { application.sendBroadcast(disconnectIntent) }
        verify(exactly = 1) { application.stopService(any()) }
    }

    private fun preferences(): Preferences = mockk<Preferences>(relaxed = true).also { preferences ->
        every { preferences.modularSessionFlow } returns MutableStateFlow(false)
        every { preferences.modularSession } returns false
    }

    private fun phoneLinkMonitor(): PhoneLinkMonitor = mockk<PhoneLinkMonitor>(relaxed = true).also {
        every { it.snapshot } returns MutableStateFlow(PhoneLinkSignals())
    }

    private fun coordinator(): AutoConnectCoordinator = mockk<AutoConnectCoordinator>(relaxed = true).also {
        every { it.pilotState } returns MutableStateFlow(
            ModularPilotState(
                sequence = 0,
                view = ModularPilotView(0, 0, ModularPilotConnection.Closed),
            ),
        )
    }
}
