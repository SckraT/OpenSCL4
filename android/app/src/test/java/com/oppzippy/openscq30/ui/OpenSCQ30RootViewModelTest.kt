package com.oppzippy.openscq30.ui

import android.content.Intent
import android.content.ServiceConnection
import android.util.Log
import androidx.lifecycle.ViewModelStore
import com.oppzippy.openscq30.OpenSCQ30Application
import com.oppzippy.openscq30.R
import com.oppzippy.openscq30.android.IntentFactory
import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import com.oppzippy.openscq30.features.equalizer.storage.LegacyEqualizerProfileDao
import com.oppzippy.openscq30.features.modular.FakeStoredQuickPresetLibrary
import com.oppzippy.openscq30.features.modular.ModularDeviceService
import com.oppzippy.openscq30.features.modular.ModularPilotCommandFailure
import com.oppzippy.openscq30.features.modular.ModularPilotConnection
import com.oppzippy.openscq30.features.modular.ModularPilotFailure
import com.oppzippy.openscq30.features.modular.ModularPilotIoStage
import com.oppzippy.openscq30.features.modular.ModularPilotOperationError
import com.oppzippy.openscq30.features.modular.ModularPilotPresetStopReason
import com.oppzippy.openscq30.features.modular.ModularPilotReadOnlyReason
import com.oppzippy.openscq30.features.modular.ModularPilotRejection
import com.oppzippy.openscq30.features.modular.ModularPilotState
import com.oppzippy.openscq30.features.modular.ModularPilotStoredPresetResult
import com.oppzippy.openscq30.features.modular.ModularPilotSurfacePresenter
import com.oppzippy.openscq30.features.modular.ModularPilotTransportFailure
import com.oppzippy.openscq30.features.modular.ModularPilotView
import com.oppzippy.openscq30.features.modular.ModularPilotWriteOutcome
import com.oppzippy.openscq30.features.modular.ModularSessionToken
import com.oppzippy.openscq30.features.modular.StoredQuickPresetsState
import com.oppzippy.openscq30.features.modular.snapshot
import com.oppzippy.openscq30.features.modular.snapshot as fakeSnapshot
import com.oppzippy.openscq30.features.modular.summaryRes
import com.oppzippy.openscq30.features.modular.toPilotSnapshot
import com.oppzippy.openscq30.features.phonelink.BluetoothAccess
import com.oppzippy.openscq30.features.phonelink.PhoneLinkControlGate
import com.oppzippy.openscq30.features.phonelink.PhoneLinkMonitor
import com.oppzippy.openscq30.features.phonelink.PhoneLinkSignals
import com.oppzippy.openscq30.features.preferences.Preferences
import com.oppzippy.openscq30.features.soundcoredevice.service.ConnectionStatus
import com.oppzippy.openscq30.features.soundcoredevice.service.DeviceConnectionManager
import com.oppzippy.openscq30.features.soundcoredevice.service.DeviceService
import com.oppzippy.openscq30.features.statusnotification.storage.FeaturedSettingSlot
import com.oppzippy.openscq30.features.statusnotification.storage.FeaturedSettingSlotDao
import com.oppzippy.openscq30.features.statusnotification.storage.QuickPresetSlot
import com.oppzippy.openscq30.features.statusnotification.storage.QuickPresetSlotDao
import com.oppzippy.openscq30.lib.bindings.ModularWriteResult
import com.oppzippy.openscq30.lib.bindings.OpenScq30Device
import com.oppzippy.openscq30.lib.bindings.OpenScq30Session
import com.oppzippy.openscq30.lib.bindings.SessionFailureReason
import com.oppzippy.openscq30.lib.wrapper.PairedDevice
import com.oppzippy.openscq30.lib.wrapper.QuickPreset
import com.oppzippy.openscq30.lib.wrapper.Value
import com.oppzippy.openscq30.test.MainDispatcherRule
import com.oppzippy.openscq30.ui.deviceselection.ActiveDeviceState
import com.oppzippy.openscq30.ui.deviceselection.AppControl
import com.oppzippy.openscq30.ui.deviceselection.ControlBadge
import com.oppzippy.openscq30.ui.deviceselection.DeviceListLabels
import com.oppzippy.openscq30.ui.deviceselection.DeviceListPresenter
import com.oppzippy.openscq30.ui.deviceselection.TapAction
import com.oppzippy.openscq30.ui.deviceselection.modularListActiveDevice
import com.oppzippy.openscq30.ui.deviceselection.toAppControlSnapshot
import dagger.Lazy as DaggerLazy
import io.mockk.coEvery
import io.mockk.coVerify
import io.mockk.every
import io.mockk.mockk
import io.mockk.mockkObject
import io.mockk.mockkStatic
import io.mockk.slot
import io.mockk.unmockkObject
import io.mockk.unmockkStatic
import io.mockk.verify
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test

class OpenSCQ30RootViewModelTest {
    @get:Rule
    val mainDispatcherRule = MainDispatcherRule()

    private lateinit var application: OpenSCQ30Application
    private lateinit var intent: Intent
    private lateinit var disconnectIntent: Intent
    private lateinit var viewModel: OpenSCQ30RootViewModel
    private lateinit var store: ViewModelStore
    private lateinit var preferences: Preferences
    private lateinit var modularService: ModularDeviceService
    private lateinit var modularCoordinator: AutoConnectCoordinator
    private lateinit var modularPilotSurfacePresenter: ModularPilotSurfacePresenter
    private lateinit var modularState: MutableStateFlow<ModularPilotState>
    private lateinit var modularTarget: MutableStateFlow<String?>
    private lateinit var modularSession: MutableStateFlow<Boolean>
    private lateinit var quickPresetSlotDao: QuickPresetSlotDao
    private lateinit var featuredSettingSlotDao: FeaturedSettingSlotDao
    private lateinit var storedPresets: FakeStoredQuickPresetLibrary
    private lateinit var serviceRunning: MutableStateFlow<Boolean>
    private lateinit var phoneLinkSignals: MutableStateFlow<PhoneLinkSignals>
    private lateinit var intentFactory: IntentFactory
    private val binding = slot<ServiceConnection>()

    @Before
    fun setUp() {
        application = mockk(relaxed = true)
        intent = mockk(relaxed = true)
        disconnectIntent = mockk(relaxed = true)
        intentFactory = mockk<IntentFactory>()
        every { intentFactory(any(), any()) } returns intent
        every { intentFactory(DeviceService.ACTION_DISCONNECT) } returns disconnectIntent
        every { application.bindService(any(), capture(binding), any<Int>()) } returns true
        modularSession = MutableStateFlow(false)
        preferences = mockk(relaxed = true)
        every { preferences.modularSessionFlow } returns modularSession
        every { preferences.modularSession } answers { modularSession.value }
        modularState = MutableStateFlow(closedPilotState())
        modularTarget = MutableStateFlow(null)
        modularCoordinator = mockk(relaxed = true)
        every { modularCoordinator.pilotState } returns modularState
        modularPilotSurfacePresenter = mockk(relaxed = true)
        modularService = mockk(relaxed = true)
        quickPresetSlotDao = mockk(relaxed = true)
        featuredSettingSlotDao = mockk(relaxed = true)
        storedPresets = FakeStoredQuickPresetLibrary()
        serviceRunning = MutableStateFlow(false)
        phoneLinkSignals = MutableStateFlow(PhoneLinkSignals())
        mockkObject(DeviceService.Companion)
        every { DeviceService.isRunning } returns serviceRunning.asStateFlow()
        viewModel = newViewModel(DaggerLazy { mockk(relaxed = true) })
        store = ViewModelStore().apply { put("root", viewModel) }
    }

    private fun newViewModel(session: DaggerLazy<OpenScq30Session>): OpenSCQ30RootViewModel = OpenSCQ30RootViewModel(
        session = session,
        quickPresetSlotDao = quickPresetSlotDao,
        legacyEqualizerProfileDao = mockk<LegacyEqualizerProfileDao>(relaxed = true).also {
            every { it.all() } returns emptyFlow()
        },
        featuredSettingSlotDao = featuredSettingSlotDao,
        intentFactory = intentFactory,
        application = application,
        preferences = preferences,
        phoneLinkMonitor = mockk<PhoneLinkMonitor>(relaxed = true).also {
            every { it.snapshot } returns phoneLinkSignals
        },
        modularDeviceService = modularService,
        modularCoordinator = modularCoordinator,
        modularPilotSurfacePresenter = modularPilotSurfacePresenter,
        storedPresets = storedPresets,
        version2BreakingChangesMessage = mockk(),
    )

    private fun attachService(status: MutableStateFlow<ConnectionStatus>) {
        val service = mockk<DeviceService>()
        val binder = mockk<DeviceService.MyBinder>()
        every { service.connectionStatusFlow } returns status
        every { service.modularPilotState } returns modularState
        every { service.modularTargetAddress } returns modularTarget
        every { binder.getService() } returns service
        binding.captured.onServiceConnected(null, binder)
    }

    private fun closedPilotState(sequence: Long = 0) = ModularPilotState(
        sequence = sequence,
        view = ModularPilotView(
            revision = 0,
            generation = 0,
            connection = ModularPilotConnection.Closed,
        ),
        sessionToken = null,
    )

    private fun mockDeviceManager(): DeviceConnectionManager {
        val manager = mockk<DeviceConnectionManager>(relaxed = true)
        every { manager.device } returns mockk<OpenScq30Device>(relaxed = true)
        return manager
    }

    @After
    fun tearDown() {
        try {
            store.clear()
        } finally {
            unmockkObject(DeviceService.Companion)
        }
    }

    @Test
    fun repeatedSelectionBeforeServiceBindsStartsAndBindsOnlyOnce() {
        viewModel.selectDevice("AA:BB:CC:DD:EE:FF")
        assertEquals(
            "AA:BB:CC:DD:EE:FF",
            (viewModel.connectionStatusFlow.value as ConnectionStatus.Connecting).macAddress,
        )
        viewModel.selectDevice("aa:bb:cc:dd:ee:ff")

        verify(exactly = 1) { application.startForegroundService(any()) }
        verify(exactly = 1) { application.bindService(any(), any(), any<Int>()) }
        store.clear()
    }

    @Test
    fun repeatedSelectionWhileConnectingDoesNotRestartService() {
        viewModel.selectDevice("device")
        attachService(MutableStateFlow(ConnectionStatus.Connecting("device")))
        viewModel.selectDevice("device")

        verify(exactly = 1) { application.startForegroundService(any()) }
        verify(exactly = 1) { application.bindService(any(), any(), any<Int>()) }
        store.clear()
    }

    @Test
    fun switchingDevicesKeepsSingleBinding() {
        viewModel.selectDevice("first")
        attachService(MutableStateFlow(ConnectionStatus.Connecting("first")))
        viewModel.selectDevice("second")

        verify(exactly = 2) { application.startForegroundService(any()) }
        verify(exactly = 1) { application.bindService(any(), any(), any<Int>()) }
        verify { intent.putExtra(DeviceService.INTENT_EXTRA_MAC_ADDRESS, "second") }
        store.clear()
    }

    @Test
    fun staleConnectionStatusDoesNotClearNewSelectionOrChangeRetryAddress() {
        viewModel.selectDevice("first")
        viewModel.selectDevice("second")
        val status = MutableStateFlow<ConnectionStatus>(ConnectionStatus.Connecting("first"))
        attachService(status)
        viewModel.selectDevice("second")
        verify(exactly = 2) { application.startForegroundService(any()) }

        status.value = ConnectionStatus.Disconnected
        viewModel.retryConnection()
        assertEquals("second", (viewModel.connectionStatusFlow.value as ConnectionStatus.Connecting).macAddress)

        verify(exactly = 1) { intent.putExtra(DeviceService.INTENT_EXTRA_MAC_ADDRESS, "first") }
        verify(exactly = 2) { intent.putExtra(DeviceService.INTENT_EXTRA_MAC_ADDRESS, "second") }
        store.clear()
    }

    @Test
    fun recoveringAndLostKeepTheSettingsManagerAndTheBinding() {
        val manager = mockDeviceManager()
        val status = MutableStateFlow<ConnectionStatus>(ConnectionStatus.Connected(manager, "device"))
        viewModel.selectDevice("device")
        attachService(status)
        val settingsManager = viewModel.deviceSettingsManager.value
        assertNotNull(settingsManager)

        status.value =
            ConnectionStatus.Recovering(manager, "device", attempt = 1, reason = SessionFailureReason.TRANSPORT_LOST)
        assertSame(settingsManager, viewModel.deviceSettingsManager.value)
        assertEquals(
            "device",
            (viewModel.connectionStatusFlow.value as ConnectionStatus.Recovering).macAddress,
        )

        status.value = ConnectionStatus.Lost(manager, "device", SessionFailureReason.CONNECT_TIMED_OUT)
        assertSame(settingsManager, viewModel.deviceSettingsManager.value)
        verify(exactly = 0) { application.unbindService(any()) }
        store.clear()
    }

    @Test
    fun selectingTheDeviceWhileRecoveringDoesNotRestartTheService() {
        val manager = mockDeviceManager()
        val status = MutableStateFlow<ConnectionStatus>(ConnectionStatus.Connected(manager, "device"))
        viewModel.selectDevice("device")
        attachService(status)
        status.value =
            ConnectionStatus.Recovering(manager, "device", attempt = 1, reason = SessionFailureReason.TRANSPORT_LOST)

        viewModel.selectDevice("device")

        verify(exactly = 1) { application.startForegroundService(any()) }
        store.clear()
    }

    @Test
    fun retryFromLostStartsTheServiceAgainForTheSameDevice() {
        val manager = mockDeviceManager()
        viewModel.selectDevice("device")
        attachService(
            MutableStateFlow(ConnectionStatus.Lost(manager, "device", SessionFailureReason.CONNECT_TIMED_OUT)),
        )

        viewModel.retryConnection()

        verify(exactly = 2) { application.startForegroundService(any()) }
        verify(exactly = 2) { intent.putExtra(DeviceService.INTENT_EXTRA_MAC_ADDRESS, "device") }
        store.clear()
    }

    @Test
    fun clearingViewModelUnbindsWithoutStoppingForegroundService() {
        viewModel.selectDevice("device")
        attachService(MutableStateFlow(ConnectionStatus.Connecting("device")))
        store.clear()

        verify(exactly = 1) { application.unbindService(binding.captured) }
        verify(exactly = 0) { application.stopService(any()) }
        assertEquals(ConnectionStatus.Disconnected, viewModel.connectionStatusFlow.value)
    }

    @Test
    fun removingTheActiveDeviceStopsItsServiceAndClearsRetry() {
        viewModel.selectDevice("device")
        viewModel.onDeviceUnpaired("DEVICE")
        viewModel.retryConnection()
        verify(exactly = 1) { application.stopService(any()) }
        verify(exactly = 1) { application.startForegroundService(any()) }
        assertEquals(ConnectionStatus.Disconnected, viewModel.connectionStatusFlow.value)
        store.clear()
    }

    @Test
    fun removingAnotherSavedDevicePreservesTheActiveConnection() {
        viewModel.selectDevice("device")
        viewModel.onDeviceUnpaired("other")
        verify(exactly = 0) { application.stopService(any()) }
        assertEquals("device", (viewModel.connectionStatusFlow.value as ConnectionStatus.Connecting).macAddress)
        store.clear()
    }

    @Test
    fun explicitDisconnectStopsServiceAndUnbindsExactlyOnce() {
        viewModel.selectDevice("device")
        viewModel.stopDeviceService()
        store.clear()

        verify(exactly = 1) { application.stopService(any()) }
        verify(exactly = 1) { disconnectIntent.setPackage(application.packageName) }
        verify(exactly = 1) { application.sendBroadcast(disconnectIntent) }
        verify(exactly = 1) { application.unbindService(binding.captured) }
    }

    @Test
    fun unexpectedServiceDisconnectUnbindsAndRetryUsesLastSelectedAddress() {
        viewModel.selectDevice("device")
        attachService(MutableStateFlow(ConnectionStatus.Connecting("device")))
        binding.captured.onServiceDisconnected(null)

        verify(exactly = 1) { application.unbindService(any()) }
        viewModel.retryConnection()

        verify(exactly = 2) { application.startForegroundService(any()) }
        verify(exactly = 2) { application.bindService(any(), any(), any<Int>()) }
        verify(exactly = 2) { intent.putExtra(DeviceService.INTENT_EXTRA_MAC_ADDRESS, "device") }
        store.clear()
        verify(exactly = 2) { application.unbindService(any()) }
    }

    @Test
    fun retryAfterConnectionFailureUsesLastSelectedAddress() {
        viewModel.selectDevice("device")
        val status = MutableStateFlow<ConnectionStatus>(ConnectionStatus.Connecting("device"))
        attachService(status)
        status.value = ConnectionStatus.Disconnected
        viewModel.retryConnection()

        verify(exactly = 2) { application.startForegroundService(any()) }
        verify(exactly = 2) { intent.putExtra(DeviceService.INTENT_EXTRA_MAC_ADDRESS, "device") }
        verify(exactly = 2) { application.bindService(any(), any(), any<Int>()) }
        verify(exactly = 1) { application.unbindService(any()) }
        store.clear()
    }

    @Test
    fun failedBindDoesNotGetUnboundAndAllowsRetry() {
        every { application.bindService(any(), capture(binding), any<Int>()) } returns false
        viewModel.selectDevice("device")
        assertEquals(ConnectionStatus.Disconnected, viewModel.connectionStatusFlow.value)
        viewModel.retryConnection()
        store.clear()

        verify(exactly = 2) { application.bindService(any(), any(), any<Int>()) }
        verify(exactly = 0) { application.unbindService(any()) }
        verify(exactly = 0) { application.stopService(any()) }
    }

    @Test
    fun deniedForegroundServiceStartReturnsToDisconnectedAndCanRetry() {
        mockkStatic(Log::class)
        try {
            every { Log.e(any(), any(), any()) } returns 0
            every { application.startForegroundService(any()) } throws SecurityException("permission denied")

            viewModel.selectDevice("device")
            assertEquals(ConnectionStatus.Disconnected, viewModel.connectionStatusFlow.value)

            every { application.startForegroundService(any()) } returns null
            viewModel.retryConnection()
            assertEquals("device", (viewModel.connectionStatusFlow.value as ConnectionStatus.Connecting).macAddress)
            verify(exactly = 2) { application.startForegroundService(any()) }
        } finally {
            unmockkStatic(Log::class)
        }
    }

    @Test
    fun closedModeUsesTheModularFlowOnlyAfterTheSelectedTargetOwnsTheState() {
        modularSession.value = true
        val mac = "AA:BB:CC:DD:EE:FF"
        viewModel.selectDevice(mac)
        attachService(MutableStateFlow(ConnectionStatus.AwaitingConnection))
        assertNull(viewModel.modularScreenState.value)
        assertNull(viewModel.deviceSettingsManager.value)

        modularState.value = stateOf(
            sequence = 1,
            connection = ModularPilotConnection.Connecting,
        )
        assertNull("the old target must not be shown under a new selection", viewModel.modularScreenState.value)

        modularTarget.value = mac
        assertEquals(mac, viewModel.modularScreenState.value?.address)
        assertTrue(
            viewModel.modularScreenState.value?.pilotState?.view?.connection is ModularPilotConnection.Connecting,
        )

        modularState.value = stateOf(
            sequence = 2,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
        )
        val ready = viewModel.modularScreenState.value
        assertEquals(2L, ready?.pilotState?.sequence)
        assertEquals("A3954", ready?.pilotState?.snapshot()?.model)
        assertNull(viewModel.deviceSettingsManager.value)
        verify(exactly = 1) { application.startForegroundService(any()) }
    }

    @Test
    fun closedModeScreenNeverCreatesTheLegacySession() {
        var legacyCalls = 0
        val legacySession = object : DaggerLazy<OpenScq30Session> {
            override fun get(): OpenScq30Session {
                legacyCalls++
                error("the closed mode must not create the legacy session")
            }
        }
        val closedViewModel = newViewModel(legacySession)
        val closedStore = ViewModelStore().apply { put("closed", closedViewModel) }
        try {
            modularSession.value = true
            val mac = "AA:BB:CC:DD:EE:FF"
            val next = "11:22:33:44:55:66"
            val serviceStatus = MutableStateFlow<ConnectionStatus>(ConnectionStatus.AwaitingConnection)
            closedViewModel.selectDevice(mac)
            attachService(serviceStatus)
            modularTarget.value = mac
            modularState.value = stateOf(
                sequence = 2,
                revision = 1,
                connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
                token = 9,
            )
            assertEquals(mac, closedViewModel.modularScreenState.value?.address)
            assertNull(closedViewModel.deviceSettingsManager.value)

            // A modular reconnect changes only the modular state; the legacy session stays unrequested.
            modularState.value = stateOf(
                sequence = 3,
                revision = 1,
                connection = ModularPilotConnection.Connecting,
                token = 9,
                generation = 2,
            )
            modularState.value = stateOf(
                sequence = 4,
                revision = 2,
                connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
                token = 10,
                generation = 2,
            )
            assertEquals(mac, closedViewModel.modularScreenState.value?.address)

            // Switching the saved target in closed mode keeps the same service and legacy session unused.
            closedViewModel.selectDevice(next)
            modularTarget.value = next
            modularState.value = stateOf(
                sequence = 5,
                revision = 1,
                connection = ModularPilotConnection.Connecting,
                token = 11,
                targetKey = 2,
            )
            assertEquals(next, closedViewModel.modularScreenState.value?.address)
            assertNull(closedViewModel.deviceSettingsManager.value)

            // An explicit stop and the final clear release the screen without requesting a legacy session.
            closedViewModel.stopDeviceService()
            assertEquals(ConnectionStatus.Disconnected, closedViewModel.connectionStatusFlow.value)
            assertNull(closedViewModel.modularScreenState.value)
            closedStore.clear()
            assertNull(closedViewModel.deviceSettingsManager.value)
            assertEquals("the closed mode must not request the legacy session", 0, legacyCalls)
        } finally {
            closedStore.clear()
        }
    }

    @Test
    fun aClosedToLegacyHandoverKeepsTheBoundServiceAndShowsTheLegacyConnection() {
        serviceRunning.value = true
        modularSession.value = true
        val prior = "AA:BB:CC:DD:EE:FF"
        val next = "11:22:33:44:55:66"
        val legacyStatus = MutableStateFlow<ConnectionStatus>(ConnectionStatus.AwaitingConnection)
        viewModel.selectDevice(prior)
        attachService(legacyStatus)
        modularTarget.value = prior
        modularState.value = stateOf(
            sequence = 2,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
        )
        assertEquals(prior, viewModel.modularScreenState.value?.address)
        verify(exactly = 1) { application.bindService(any(), any(), any<Int>()) }

        // The preference is off and another saved device is selected. DeviceServiceConnections.switchToLegacy
        // releases the modular session on the same live service and then connects the legacy path.
        modularSession.value = false
        every { modularCoordinator.wasExplicitlyDisconnected() } returns true
        viewModel.selectDevice(next)
        modularTarget.value = null
        modularState.value = closedPilotState(sequence = 3)

        assertTrue(
            "the handover's Closed revision must not unbind the live service",
            viewModel.connectionStatusFlow.value is ConnectionStatus.Connecting,
        )
        verify(exactly = 0) { application.unbindService(any()) }

        legacyStatus.value = ConnectionStatus.Connecting(next)
        assertTrue(viewModel.connectionStatusFlow.value is ConnectionStatus.Connecting)
        val manager = mockDeviceManager()
        legacyStatus.value = ConnectionStatus.Connected(manager, next)
        assertEquals(next, viewModel.connectionStatusFlow.value.macAddress)
        assertSame(manager, viewModel.connectionStatusFlow.value.deviceManager)
        assertNotNull("the screen sees the legacy settings manager", viewModel.deviceSettingsManager.value)
        assertNull(viewModel.modularScreenState.value)
        verify(exactly = 0) { application.unbindService(any()) }
        verify(exactly = 0) { application.stopService(any()) }
        store.clear()
    }

    @Test
    fun aServiceStopStillUnbindsTheClosedModeScreen() {
        serviceRunning.value = true
        val mac = "AA:BB:CC:DD:EE:FF"
        viewModel.selectDevice(mac)
        attachService(MutableStateFlow<ConnectionStatus>(ConnectionStatus.AwaitingConnection))
        modularTarget.value = mac
        modularState.value = stateOf(
            sequence = 2,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
        )
        assertEquals(mac, viewModel.modularScreenState.value?.address)

        // The receiver's explicit Disconnect stops the service; DeviceService publishes isRunning=false.
        serviceRunning.value = false

        verify(exactly = 1) { application.unbindService(any()) }
        assertEquals(ConnectionStatus.Disconnected, viewModel.connectionStatusFlow.value)
        assertNull(viewModel.modularScreenState.value)
    }

    @Test
    fun switchingSelectionDoesNotShowThePreviousDevicesSnapshotInTheNewCard() {
        modularSession.value = true
        val first = "AA:BB:CC:DD:EE:FF"
        val second = "11:22:33:44:55:66"
        viewModel.selectDevice(first)
        attachService(MutableStateFlow(ConnectionStatus.AwaitingConnection))
        modularTarget.value = first
        modularState.value = stateOf(
            sequence = 1,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
        )
        assertEquals("A3954", viewModel.modularScreenState.value?.pilotState?.snapshot()?.model)

        viewModel.selectDevice(second)
        assertNull("the old device must disappear as soon as the target changes", viewModel.modularScreenState.value)

        modularTarget.value = second
        assertNull(
            "the old revision must wait for a fresh revision of the new target",
            viewModel.modularScreenState.value,
        )

        modularState.value = stateOf(
            sequence = 2,
            revision = 0,
            connection = ModularPilotConnection.Connecting,
            token = null,
            targetKey = 2,
        )
        assertEquals(second, viewModel.modularScreenState.value?.address)
        assertNull(viewModel.modularScreenState.value?.pilotState?.snapshot())

        modularState.value = stateOf(
            sequence = 3,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3062")),
            token = 10,
            targetKey = 2,
        )
        assertEquals("A3062", viewModel.modularScreenState.value?.pilotState?.snapshot()?.model)
        assertEquals(
            "the first device's snapshot is no longer reachable",
            3L,
            viewModel.modularScreenState.value?.pilotState?.sequence,
        )
    }

    @Test
    fun aNewSequenceFromTheOldSessionAfterTheTargetChangeIsNotShownForTheNewDevice() {
        modularSession.value = true
        val first = "AA:BB:CC:DD:EE:FF"
        val second = "11:22:33:44:55:66"
        viewModel.selectDevice(first)
        attachService(MutableStateFlow(ConnectionStatus.AwaitingConnection))
        modularTarget.value = first
        modularState.value = stateOf(
            sequence = 1,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
            targetKey = 1,
        )
        assertEquals("A3954", viewModel.modularScreenState.value?.pilotState?.snapshot()?.model)

        viewModel.selectDevice(second)
        // The service already exposes the selected address while the coordinator still owns the old
        // campaign. Its live session can publish another revision in that window; that revision keeps
        // the old campaign key and must not appear under the new target.
        modularTarget.value = second
        modularState.value = stateOf(
            sequence = 2,
            revision = 2,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
            targetKey = 1,
        )
        assertNull(viewModel.modularScreenState.value)

        modularState.value = stateOf(
            sequence = 3,
            revision = 0,
            connection = ModularPilotConnection.Connecting,
            token = null,
            targetKey = 2,
        )
        assertEquals(second, viewModel.modularScreenState.value?.address)
        assertNull(viewModel.modularScreenState.value?.pilotState?.snapshot())

        modularState.value = stateOf(
            sequence = 4,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3062")),
            token = 10,
            targetKey = 2,
        )
        assertEquals("A3062", viewModel.modularScreenState.value?.pilotState?.snapshot()?.model)
    }

    @Test
    fun retryingAFailedModularSessionUsesTheCoordinatorWithTheDisplayedRevision() {
        modularSession.value = true
        val mac = "AA:BB:CC:DD:EE:FF"
        viewModel.selectDevice(mac)
        attachService(MutableStateFlow(ConnectionStatus.AwaitingConnection))
        modularTarget.value = mac
        modularState.value = stateOf(
            sequence = 1,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
        )
        modularState.value = stateOf(
            sequence = 3,
            revision = 2,
            connection = ModularPilotConnection.Failed(
                failure = com.oppzippy.openscq30.features.modular.ModularPilotFailure.Transport(
                    stage = ModularPilotIoStage.RECEIVE,
                    failure = ModularPilotTransportFailure.DISCONNECTED,
                ),
                lastConfirmed = readySnapshot("A3954"),
            ),
            token = 9,
        )

        viewModel.retryConnection()

        verify(exactly = 1) { modularCoordinator.requestSessionOpen(expectedRevision = 3L) }
        verify(exactly = 1) { application.startForegroundService(any()) }
    }

    @Test
    fun retryingAReconnectingModularSessionRequestsAReopenBoundToTheDisplayedRevision() {
        modularSession.value = true
        val mac = "AA:BB:CC:DD:EE:FF"
        viewModel.selectDevice(mac)
        attachService(MutableStateFlow(ConnectionStatus.AwaitingConnection))
        modularTarget.value = mac
        modularState.value = stateOf(
            sequence = 5,
            revision = 2,
            connection = ModularPilotConnection.Reconnecting(
                lastConfirmed = readySnapshot("A3954"),
                failure = com.oppzippy.openscq30.features.modular.ModularPilotFailure.Transport(
                    stage = ModularPilotIoStage.RECEIVE,
                    failure = ModularPilotTransportFailure.DISCONNECTED,
                ),
            ),
            token = 9,
        )

        viewModel.retryConnection()

        verify(exactly = 1) { modularCoordinator.requestSessionReopen(expectedRevision = 5L) }
        verify(exactly = 0) { modularCoordinator.requestSessionOpen(any()) }
        store.clear()
    }

    @Test
    fun openingAndRetryingAnAmbiguousD1202ReopensTheSessionWithoutJoiningIt() {
        modularSession.value = true
        val mac = "AA:BB:CC:DD:EE:FF"
        every { modularCoordinator.activeTargetAddress() } returns mac
        val connection = ModularPilotConnection.ReadOnly(
            reason = ModularPilotReadOnlyReason.AMBIGUOUS_MODEL,
            model = "D1202",
            lastConfirmed = null,
        )
        modularState.value = stateOf(
            sequence = 3,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("D1202")),
            token = 8,
        )
        phoneLinkSignals.value = PhoneLinkSignals(BluetoothAccess.Off)
        store.clear()
        viewModel = newViewModel(DaggerLazy { mockk(relaxed = true) })
        store = ViewModelStore().apply { put("read-only-root", viewModel) }
        assertTrue("the test starts with Bluetooth off", viewModel.phoneLinkBlockedState.value)
        phoneLinkSignals.value = PhoneLinkSignals(BluetoothAccess.Ready)
        modularState.value = stateOf(sequence = 4, revision = 2, connection = connection, token = 9)
        val listSession = requireNotNull(viewModel.modularListSessionState.value)
        val listed = phoneLinkGatedActiveDevice(
            address = listSession.address,
            phoneLinkBlocked = viewModel.phoneLinkBlockedState.value,
            phoneLinkSyncing = viewModel.phoneLinkSyncingState.value,
            connected = modularListActiveDevice(mac, listSession.pilotState, showOneEarbudBadge = true),
        )
        assertTrue("a settled read-only session keeps writes blocked", viewModel.phoneLinkBlockedState.value)
        val row = DeviceListPresenter.present(
            devices = listOf(PairedDevice(mac, "SoundcoreD1202", false)),
            phoneLink = PhoneLinkSignals(access = BluetoothAccess.Ready),
            appControl = listed.toAppControlSnapshot(),
        ).featured
        val selected = requireNotNull(row)
        assertEquals(TapAction.Open, selected.tapAction)
        assertEquals(R.string.modular_pilot_status_read_only, DeviceListLabels.controlBadge(selected.controlBadge))
        assertEquals(connection.reason.summaryRes(), selected.readOnlySummaryRes)

        viewModel.selectDevice(mac)
        attachService(MutableStateFlow(ConnectionStatus.AwaitingConnection))
        modularTarget.value = mac
        // A manual open from an unbound Activity republishes the live campaign, without reopening it.
        modularState.value = modularState.value.copy(sequence = 5L, targetKey = 2L)
        assertEquals(connection, viewModel.modularScreenState.value?.pilotState?.view?.connection)
        viewModel.retryConnection()

        verify(exactly = 1) { modularCoordinator.requestSessionReopen(expectedRevision = 5L) }
        verify(exactly = 0) { modularCoordinator.requestSessionOpen(any()) }
    }

    @Test
    fun retryingAReadySessionWithAnUnresolvedPeerReadRequestsAFreshSession() {
        modularSession.value = true
        val mac = "AA:BB:CC:DD:EE:FF"
        viewModel.selectDevice(mac)
        attachService(MutableStateFlow(ConnectionStatus.AwaitingConnection))
        modularTarget.value = mac
        val state = stateOf(
            sequence = 5,
            revision = 2,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
        )
        modularState.value = state.copy(view = state.view.copy(peerReadRequiresReconnect = true))

        viewModel.retryConnection()

        verify(exactly = 1) { modularCoordinator.requestSessionReopen(expectedRevision = 5L) }
        verify(exactly = 0) { modularCoordinator.requestSessionOpen(any()) }
    }

    @Test
    fun anOldSourcesRetryNeverTargetsTheReplacementDevice() {
        modularSession.value = true
        val first = "AA:BB:CC:DD:EE:FF"
        val second = "AA:BB:CC:DD:EE:11"
        fun readyWithUnresolvedPeers(sequence: Long, token: Long, key: Long): ModularPilotState {
            val state = stateOf(
                sequence = sequence,
                revision = 2,
                connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
                token = token,
                targetKey = key,
            )
            return state.copy(view = state.view.copy(peerReadRequiresReconnect = true))
        }
        viewModel.selectDevice(first)
        attachService(MutableStateFlow(ConnectionStatus.AwaitingConnection))
        modularTarget.value = first
        modularState.value = readyWithUnresolvedPeers(sequence = 3L, token = 9L, key = 1L)
        val shown = requireNotNull(viewModel.modularScreenState.value)

        viewModel.selectDevice(second)
        modularTarget.value = second
        modularState.value = readyWithUnresolvedPeers(sequence = 4L, token = 10L, key = 2L)
        assertEquals(second, viewModel.modularScreenState.value?.address)

        viewModel.retryModularConnection(shown)

        verify(exactly = 0) { modularCoordinator.requestSessionReopen(any(), any()) }
    }

    @Test
    fun thePhoneLinkGateBlocksRealDeviceWrites() {
        modularSession.value = true
        val mac = "AA:BB:CC:DD:EE:FF"
        every { modularCoordinator.activeTargetAddress() } returns mac
        phoneLinkSignals.value = PhoneLinkSignals(BluetoothAccess.Off)
        viewModel.selectDevice(mac)
        attachService(MutableStateFlow(ConnectionStatus.AwaitingConnection))
        modularTarget.value = mac
        modularState.value = stateOf(
            sequence = 2,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
        )

        assertTrue(viewModel.phoneLinkBlockedState.value)
        viewModel.setModularSettingValues(listOf("ambientSoundMode" to Value.StringValue("Normal")))
        assertTrue(viewModel.modularPendingWrites.value.isEmpty())
        assertNull(viewModel.modularWriteFeedback.value)
        store.clear()
    }

    @Test
    fun theRootGateAgreesWithTheOtherOwnersOnTheSameSharedState() {
        modularSession.value = true
        val mac = "AA:BB:CC:DD:EE:FF"
        every { modularCoordinator.activeTargetAddress() } returns mac
        phoneLinkSignals.value = PhoneLinkSignals(
            access = BluetoothAccess.Ready,
            profileAddresses = setOf(mac),
            aclAddresses = setOf(mac),
        )
        viewModel.selectDevice(mac)
        attachService(MutableStateFlow(ConnectionStatus.AwaitingConnection))
        modularTarget.value = mac
        modularState.value = stateOf(
            sequence = 2,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
        )
        val otherOwner = PhoneLinkControlGate()
        fun otherOwnerBlocked(): Boolean = otherOwner.update(
            signals = phoneLinkSignals.value,
            address = mac,
            liveSession = true,
            sessionToken = modularState.value.sessionToken,
            ready = true,
        ).blocked

        assertTrue(!viewModel.phoneLinkBlockedState.value)
        assertTrue(!otherOwnerBlocked())

        phoneLinkSignals.value = PhoneLinkSignals(
            access = BluetoothAccess.Ready,
            profileAddresses = setOf(mac),
            aclAddresses = setOf(mac),
            disconnectedAddresses = setOf(mac),
        )
        assertTrue(viewModel.phoneLinkBlockedState.value)
        assertTrue(otherOwnerBlocked())

        // The link returns, but the pre-loss Ready revision is not a fresh synchronization.
        phoneLinkSignals.value = PhoneLinkSignals(
            access = BluetoothAccess.Ready,
            profileAddresses = setOf(mac),
            aclAddresses = setOf(mac),
        )
        assertTrue("the root stays blocked on the pre-loss Ready", viewModel.phoneLinkBlockedState.value)
        assertTrue(otherOwnerBlocked())

        // Republishing the same confirmed snapshot under a new sequence keeps both gates blocked.
        modularState.value = stateOf(
            sequence = 3,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
        )
        assertTrue("a republished Ready stays blocked on the root gate", viewModel.phoneLinkBlockedState.value)
        assertTrue("a republished Ready stays blocked on the other owner gate", otherOwnerBlocked())

        modularState.value = stateOf(
            sequence = 4,
            revision = 2,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
        )
        assertTrue("a local revision stays blocked on the root gate", viewModel.phoneLinkBlockedState.value)
        assertTrue("a local revision stays blocked on the other owner gate", otherOwnerBlocked())

        modularState.value = stateOf(
            sequence = 5,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 10,
        )
        assertTrue("a new Ready session clears the root gate", !viewModel.phoneLinkBlockedState.value)
        assertTrue("a new Ready session clears the other owner gate", !otherOwnerBlocked())
        store.clear()
    }

    @Test
    fun aDemoTargetWithoutARealAddressIsNotGatedByThePhoneLink() {
        modularSession.value = true
        val mac = "AA:BB:CC:DD:EE:FF"
        every { modularCoordinator.activeTargetAddress() } returns null
        phoneLinkSignals.value = PhoneLinkSignals(BluetoothAccess.Off)
        viewModel.selectDevice(mac)
        attachService(MutableStateFlow(ConnectionStatus.AwaitingConnection))
        modularTarget.value = mac
        modularState.value = stateOf(
            sequence = 2,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
        )

        assertTrue(
            "a demo target has no real phone link to gate on",
            !viewModel.phoneLinkBlockedState.value,
        )
        store.clear()
    }

    @Test
    fun aTransientlyEmptyPhoneLinkSnapshotWithALiveSessionDoesNotBlockControl() {
        modularSession.value = true
        val mac = "AA:BB:CC:DD:EE:FF"
        every { modularCoordinator.activeTargetAddress() } returns mac
        phoneLinkSignals.value = PhoneLinkSignals(BluetoothAccess.Ready)
        viewModel.selectDevice(mac)
        attachService(MutableStateFlow(ConnectionStatus.AwaitingConnection))
        modularTarget.value = mac
        modularState.value = stateOf(
            sequence = 2,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
        )

        assertTrue(!viewModel.phoneLinkBlockedState.value)
        store.clear()
    }

    @Test
    fun selectingTheActiveClosedModeDeviceAdoptsItsSessionWithoutStartingAnotherOpen() {
        modularSession.value = true
        val mac = "AA:BB:CC:DD:EE:FF"
        viewModel.selectDevice(mac)
        attachService(MutableStateFlow(ConnectionStatus.AwaitingConnection))
        modularTarget.value = mac
        modularState.value = stateOf(
            sequence = 4,
            revision = 3,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
        )

        viewModel.selectDevice(mac)

        verify(exactly = 1) { application.startForegroundService(any()) }
        assertEquals(4L, viewModel.modularScreenState.value?.pilotState?.sequence)
    }

    @Test
    fun forgettingTheAdoptedModularTargetWithoutASelectionStopsTheService() {
        val selectedElsewhere = "11:22:33:44:55:66"
        val activeModular = "AA:BB:CC:DD:EE:FF"
        viewModel.selectDevice(selectedElsewhere)
        attachService(MutableStateFlow(ConnectionStatus.AwaitingConnection))
        modularTarget.value = activeModular
        modularState.value = stateOf(
            sequence = 4,
            revision = 3,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
        )
        // A view model created after Activity recreation has no selection; the target presentation and
        // the service flow still attach the active session to the forgotten saved record.
        assertEquals(activeModular, viewModel.modularScreenState.value?.address)

        viewModel.onDeviceUnpaired(activeModular)

        verify(exactly = 1) { application.sendBroadcast(disconnectIntent) }
        verify(exactly = 1) { application.stopService(any()) }
        assertNull(viewModel.modularScreenState.value)
    }

    @Test
    fun anUnboundLiveModularSessionProjectsOntoTheDeviceListAsControlled() {
        val mac = "AA:BB:CC:DD:EE:FF"
        every { modularCoordinator.activeTargetAddress() } returns mac
        modularState.value = stateOf(
            sequence = 2,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
        )

        assertNull("the bound screen state is empty on a cold start", viewModel.modularScreenState.value)
        val session = requireNotNull(viewModel.modularLiveSessionState.value)
        assertEquals(mac, session.address)
        val listSession = requireNotNull(viewModel.modularListSessionState.value)
        assertEquals("the list shows the live session while nothing is bound", mac, listSession.address)
        assertSame(session.pilotState, listSession.pilotState)
        val activeDevice = requireNotNull(
            modularListActiveDevice(session.address, session.pilotState, showOneEarbudBadge = true),
        )
        assertEquals(ActiveDeviceState.Connected, activeDevice.state)

        val list = DeviceListPresenter.present(
            devices = listOf(PairedDevice(mac, "SoundcoreA3954", false)),
            phoneLink = PhoneLinkSignals(access = BluetoothAccess.Ready),
            appControl = activeDevice.toAppControlSnapshot(),
            lastDeviceMacAddress = mac,
        )
        assertEquals(AppControl.Controlling, list.featured?.control)
        assertEquals(ControlBadge.Active, list.featured?.controlBadge)
        assertEquals(TapAction.Open, list.featured?.tapAction)
    }

    @Test
    fun aBoundScreenStateForTheSameDeviceWinsOverTheLiveSessionOnTheDeviceList() {
        val mac = "AA:BB:CC:DD:EE:FF"
        modularSession.value = true
        viewModel.selectDevice(mac)
        attachService(MutableStateFlow(ConnectionStatus.AwaitingConnection))
        modularTarget.value = mac
        every { modularCoordinator.activeTargetAddress() } returns mac
        modularState.value = stateOf(
            sequence = 4,
            revision = 3,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
        )

        val bound = requireNotNull(viewModel.modularScreenState.value)
        assertEquals(mac, bound.address)
        assertEquals(mac, viewModel.modularLiveSessionState.value?.address)
        assertEquals(
            "the bound state of the live device is accepted",
            mac,
            viewModel.modularListSessionState.value?.address,
        )
    }

    @Test
    fun aStaleSavedTargetDoesNotHideTheActiveDeviceOnTheDeviceList() {
        val activeMac = "11:22:33:44:55:66"
        val savedMac = "AA:BB:CC:DD:EE:FF"
        modularSession.value = true
        viewModel.selectDevice(savedMac)
        attachService(MutableStateFlow(ConnectionStatus.AwaitingConnection))
        modularTarget.value = savedMac
        every { modularCoordinator.activeTargetAddress() } returns activeMac
        modularState.value = stateOf(
            sequence = 4,
            revision = 3,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
        )

        assertEquals(
            "the bound state still names the saved target",
            savedMac,
            viewModel.modularScreenState.value?.address,
        )
        val live = requireNotNull(viewModel.modularLiveSessionState.value)
        assertEquals(activeMac, live.address)
        val listSession = requireNotNull(viewModel.modularListSessionState.value)
        assertEquals("the live device wins over a stale bound target", activeMac, listSession.address)
        assertSame(live.pilotState, listSession.pilotState)

        val activeDevice = requireNotNull(
            modularListActiveDevice(listSession.address, listSession.pilotState, showOneEarbudBadge = true),
        )
        assertEquals(ActiveDeviceState.Connected, activeDevice.state)
        val list = DeviceListPresenter.present(
            devices = listOf(
                PairedDevice(savedMac, "SoundcoreA3954", false),
                PairedDevice(activeMac, "SoundcoreA3954", false),
            ),
            phoneLink = PhoneLinkSignals(access = BluetoothAccess.Ready),
            appControl = activeDevice.toAppControlSnapshot(),
            lastDeviceMacAddress = savedMac,
        )
        assertEquals(
            "the active device is featured instead of the saved target",
            activeMac,
            list.featured?.device?.macAddress,
        )
        assertEquals(AppControl.Controlling, list.featured?.control)
        assertEquals(TapAction.Open, list.featured?.tapAction)
        assertEquals(
            "the saved target is not presented as controlled",
            AppControl.NotControlling,
            list.others.single().control,
        )
    }

    @Test
    fun aLiveReadOnlyOrPoweringOffSessionProjectsOntoTheDeviceListWithoutOfferingConnect() {
        val mac = "AA:BB:CC:DD:EE:FF"
        every { modularCoordinator.activeTargetAddress() } returns mac

        modularState.value = stateOf(
            sequence = 2,
            revision = 1,
            connection = ModularPilotConnection.ReadOnly(
                reason = ModularPilotReadOnlyReason.UNKNOWN_IDENTITY,
                model = "A3954",
                lastConfirmed = readySnapshot("A3954"),
            ),
            token = 9,
        )
        val readOnly = requireNotNull(viewModel.modularListSessionState.value)
        assertEquals(mac, readOnly.address)
        assertEquals(
            ActiveDeviceState.ReadOnly,
            requireNotNull(modularListActiveDevice(mac, readOnly.pilotState, showOneEarbudBadge = true)).state,
        )

        modularState.value = stateOf(sequence = 3, connection = ModularPilotConnection.PoweringOff)
        val poweringOff = requireNotNull(viewModel.modularListSessionState.value)
        assertEquals(mac, poweringOff.address)
        assertEquals(
            ActiveDeviceState.Connecting,
            requireNotNull(modularListActiveDevice(mac, poweringOff.pilotState, showOneEarbudBadge = true)).state,
        )
    }

    @Test
    fun aViewModelCreatedOnAColdStartWithARunningServiceSeesTheLiveSessionBeforeAnyBinding() {
        val mac = "AA:BB:CC:DD:EE:FF"
        serviceRunning.value = true
        every { modularCoordinator.activeTargetAddress() } returns mac
        modularState.value = stateOf(
            sequence = 2,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
        )

        val coldStartViewModel = newViewModel(DaggerLazy { mockk(relaxed = true) })
        val coldStartStore = ViewModelStore().apply { put("cold-start-root", coldStartViewModel) }
        try {
            // The harness view model also reacts to the running service; the cold-start one binds on its own.
            verify(atLeast = 1) { application.bindService(any(), any(), any<Int>()) }
            assertNull(
                "the bound state must wait for the service callback",
                coldStartViewModel.modularScreenState.value,
            )
            val live = requireNotNull(coldStartViewModel.modularLiveSessionState.value)
            assertEquals(mac, live.address)
            val listSession = requireNotNull(coldStartViewModel.modularListSessionState.value)
            assertEquals("the live session is already in the list before the binding", mac, listSession.address)
            val activeDevice = requireNotNull(
                modularListActiveDevice(listSession.address, listSession.pilotState, showOneEarbudBadge = true),
            )
            assertEquals(ActiveDeviceState.Connected, activeDevice.state)
            verify(exactly = 0) { application.startForegroundService(any()) }
            verify(exactly = 0) { modularCoordinator.requestSavedDeviceOpen(any(), any(), any()) }
            verify(exactly = 0) { modularCoordinator.requestSessionOpen(any()) }
        } finally {
            coldStartStore.clear()
        }
    }

    @Test
    fun aLiveSessionIsShownWithoutAnyServiceBinding() {
        val mac = "AA:BB:CC:DD:EE:FF"
        every { modularCoordinator.activeTargetAddress() } returns mac
        modularState.value = stateOf(
            sequence = 2,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
        )

        val unboundViewModel = newViewModel(DaggerLazy { mockk(relaxed = true) })
        val unboundStore = ViewModelStore().apply { put("unbound-root", unboundViewModel) }
        try {
            verify(exactly = 0) { application.bindService(any(), any(), any<Int>()) }
            assertNull("no service is bound on this cold start", unboundViewModel.modularScreenState.value)
            val listSession = requireNotNull(unboundViewModel.modularListSessionState.value)
            assertEquals(mac, listSession.address)
            val activeDevice = requireNotNull(
                modularListActiveDevice(listSession.address, listSession.pilotState, showOneEarbudBadge = true),
            )
            assertEquals(ActiveDeviceState.Connected, activeDevice.state)
            val list = DeviceListPresenter.present(
                devices = listOf(PairedDevice(mac, "SoundcoreA3954", false)),
                phoneLink = PhoneLinkSignals(access = BluetoothAccess.Ready),
                appControl = activeDevice.toAppControlSnapshot(),
                lastDeviceMacAddress = mac,
            )
            assertEquals(AppControl.Controlling, list.featured?.control)
            assertEquals(TapAction.Open, list.featured?.tapAction)
            verify(exactly = 0) { application.startForegroundService(any()) }
            verify(exactly = 0) { modularCoordinator.requestSavedDeviceOpen(any(), any(), any()) }
            verify(exactly = 0) { modularCoordinator.requestSessionOpen(any()) }
        } finally {
            unboundStore.clear()
        }
    }

    @Test
    fun aLateServiceBindingAdoptsTheLiveSessionWithoutStartingAnotherOpen() {
        val mac = "AA:BB:CC:DD:EE:FF"
        serviceRunning.value = true
        every { modularCoordinator.activeTargetAddress() } returns mac
        modularState.value = stateOf(
            sequence = 2,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
        )

        val lateViewModel = newViewModel(DaggerLazy { mockk(relaxed = true) })
        val lateStore = ViewModelStore().apply { put("late-root", lateViewModel) }
        try {
            assertNull(lateViewModel.modularScreenState.value)
            assertEquals(mac, lateViewModel.modularListSessionState.value?.address)

            modularTarget.value = mac
            attachService(MutableStateFlow(ConnectionStatus.AwaitingConnection))

            val bound = requireNotNull(lateViewModel.modularScreenState.value)
            assertEquals(mac, bound.address)
            val listSession = requireNotNull(lateViewModel.modularListSessionState.value)
            assertEquals(mac, listSession.address)
            verify(atLeast = 1) { application.bindService(any(), any(), any<Int>()) }
            verify(exactly = 0) { application.startForegroundService(any()) }
            verify(exactly = 0) { modularCoordinator.requestSavedDeviceOpen(any(), any(), any()) }
            verify(exactly = 0) { modularCoordinator.requestSessionOpen(any()) }
        } finally {
            lateStore.clear()
        }
    }

    @Test
    fun aTargetChangeAroundActivityCreationShowsTheNewDeviceIdentityAndNeverTheOldSnapshot() {
        val first = "AA:BB:CC:DD:EE:FF"
        val second = "11:22:33:44:55:66"
        every { modularCoordinator.activeTargetAddress() } returns first
        modularState.value = stateOf(
            sequence = 2,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
            targetKey = 1,
        )

        val coldStartViewModel = newViewModel(DaggerLazy { mockk(relaxed = true) })
        val coldStartStore = ViewModelStore().apply { put("target-change-root", coldStartViewModel) }
        try {
            assertEquals(first, coldStartViewModel.modularListSessionState.value?.address)

            // The coordinator resolves another device and publishes its own fresh attempt.
            every { modularCoordinator.activeTargetAddress() } returns second
            modularState.value = stateOf(
                sequence = 3,
                revision = 0,
                connection = ModularPilotConnection.Connecting,
                token = null,
                targetKey = 2,
            )

            val changed = requireNotNull(coldStartViewModel.modularListSessionState.value)
            assertEquals(second, changed.address)
            assertTrue(changed.pilotState.view.connection is ModularPilotConnection.Connecting)
            assertNull("the old device's snapshot is not paired with the new target", changed.pilotState.snapshot())
            val activeDevice = requireNotNull(
                modularListActiveDevice(changed.address, changed.pilotState, showOneEarbudBadge = true),
            )
            assertEquals(ActiveDeviceState.Connecting, activeDevice.state)
            assertTrue(activeDevice.state != ActiveDeviceState.Connected)
            assertNull(coldStartViewModel.modularScreenState.value)
        } finally {
            coldStartStore.clear()
        }
    }

    @Test
    fun aLiveConnectingSessionDoesNotOfferConnectOnTheDeviceList() {
        val mac = "AA:BB:CC:DD:EE:FF"
        every { modularCoordinator.activeTargetAddress() } returns mac
        modularState.value = stateOf(
            sequence = 2,
            revision = 0,
            connection = ModularPilotConnection.Connecting,
            token = null,
        )

        val listSession = requireNotNull(viewModel.modularListSessionState.value)
        assertEquals(mac, listSession.address)
        val activeDevice = requireNotNull(
            modularListActiveDevice(listSession.address, listSession.pilotState, showOneEarbudBadge = true),
        )
        assertEquals(ActiveDeviceState.Connecting, activeDevice.state)
        val list = DeviceListPresenter.present(
            devices = listOf(PairedDevice(mac, "SoundcoreA3954", false)),
            phoneLink = PhoneLinkSignals(access = BluetoothAccess.Ready),
            appControl = activeDevice.toAppControlSnapshot(),
            lastDeviceMacAddress = mac,
        )
        assertEquals(AppControl.Connecting, list.featured?.control)
        assertEquals(TapAction.None, list.featured?.tapAction)
        assertTrue("a live attempt never shows a false Connect button", list.featured?.tapAction != TapAction.Connect)
    }

    @Test
    fun aFailedModularSessionShowsItsCauseAndRetryOnTheDeviceList() {
        val mac = "AA:BB:CC:DD:EE:FF"
        every { modularCoordinator.activeTargetAddress() } returns mac
        val failure = ModularPilotFailure.Transport(
            stage = ModularPilotIoStage.CONNECT,
            failure = ModularPilotTransportFailure.UNAVAILABLE,
        )
        modularState.value = stateOf(
            sequence = 2,
            revision = 1,
            connection = ModularPilotConnection.Failed(failure, lastConfirmed = null),
            token = null,
        )

        val session = requireNotNull(viewModel.modularListSessionState.value)
        val activeDevice = requireNotNull(
            modularListActiveDevice(session.address, session.pilotState, showOneEarbudBadge = true),
        )
        assertEquals(ActiveDeviceState.Failed, activeDevice.state)
        val rootAppControl = session.toAppControlSnapshot(null)
        assertEquals(rootAppControl, activeDevice.toAppControlSnapshot())
        assertEquals(failure.summaryRes(), rootAppControl.failureSummaryRes)

        val list = DeviceListPresenter.present(
            devices = listOf(PairedDevice(mac, "SoundcoreA3954", false)),
            phoneLink = PhoneLinkSignals(access = BluetoothAccess.Ready),
            appControl = rootAppControl,
            lastDeviceMacAddress = mac,
        )
        assertEquals(mac, list.featured?.device?.macAddress)
        assertEquals(failure.summaryRes(), list.featured?.failureSummaryRes)
        assertEquals(TapAction.Retry, list.featured?.tapAction)
    }

    @Test
    fun anUnboundClosedModeSelectionLeavesConnectingWhenTheCoordinatorFails() {
        modularSession.value = true
        val mac = "AA:BB:CC:DD:EE:FF"
        viewModel.selectDevice(mac)
        assertTrue(
            "the tap shows Connecting while the attempt is pending",
            viewModel.connectionStatusFlow.value is ConnectionStatus.Connecting,
        )
        assertNull("the service binding delivered no modular state", viewModel.modularScreenState.value)

        modularState.value = stateOf(
            sequence = 2,
            revision = 2,
            connection = ModularPilotConnection.Failed(
                failure = ModularPilotFailure.Timeout(ModularPilotIoStage.CONNECT),
                lastConfirmed = null,
            ),
            token = null,
        )

        assertFalse(
            "the card must leave Connecting once the coordinator window expires",
            viewModel.connectionStatusFlow.value is ConnectionStatus.Connecting,
        )
        assertEquals(ConnectionStatus.Disconnected, viewModel.connectionStatusFlow.value)
        assertNull(viewModel.modularListSessionState.value)
        val list = DeviceListPresenter.present(
            devices = listOf(PairedDevice(mac, "SoundcoreA3954", false)),
            phoneLink = PhoneLinkSignals(access = BluetoothAccess.Ready),
            appControl = viewModel.connectionStatusFlow.value.toAppControlSnapshot(),
            lastDeviceMacAddress = mac,
        )
        assertTrue("the card no longer offers the Connecting action", list.featured?.tapAction != TapAction.None)
    }

    @Test
    fun aDemoOrClosedModularSessionIsNotProjectedOntoTheDeviceList() {
        val mac = "AA:BB:CC:DD:EE:FF"
        modularState.value = stateOf(
            sequence = 2,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
        )
        assertNull("a demo target has no real RFCOMM address", viewModel.modularLiveSessionState.value)

        every { modularCoordinator.activeTargetAddress() } returns mac
        modularState.value = stateOf(
            sequence = 3,
            revision = 2,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
        )
        assertEquals(mac, viewModel.modularLiveSessionState.value?.address)

        modularState.value = stateOf(sequence = 4, connection = ModularPilotConnection.Closed)
        assertNull("a closed session has no live list entry", viewModel.modularLiveSessionState.value)
        assertNull("a closed session has no list entry either", viewModel.modularListSessionState.value)
        assertNull(
            "a closed session offers no active device",
            modularListActiveDevice(
                mac,
                stateOf(sequence = 4, connection = ModularPilotConnection.Closed),
                showOneEarbudBadge = true,
            ),
        )
    }

    @Test
    fun aLiveReadySessionWithBluetoothOffIsGatedUntilAFreshConfirmation() {
        val mac = "AA:BB:CC:DD:EE:FF"
        serviceRunning.value = true
        every { modularCoordinator.activeTargetAddress() } returns mac
        modularState.value = stateOf(
            sequence = 2,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
        )
        phoneLinkSignals.value = PhoneLinkSignals(BluetoothAccess.Off)

        val coldStartViewModel = newViewModel(DaggerLazy { mockk(relaxed = true) })
        val coldStartStore = ViewModelStore().apply { put("phone-link-root", coldStartViewModel) }
        try {
            assertEquals(mac, coldStartViewModel.modularListSessionState.value?.address)
            assertTrue(
                "Bluetooth off blocks control of the live Ready session",
                coldStartViewModel.phoneLinkBlockedState.value,
            )
            assertTrue(!coldStartViewModel.phoneLinkSyncingState.value)

            // The phone link returns, but the old Ready snapshot is still what the session shows.
            phoneLinkSignals.value = PhoneLinkSignals(BluetoothAccess.Ready)
            assertTrue("the retained Ready is not a fresh confirmation", coldStartViewModel.phoneLinkBlockedState.value)
            assertTrue(coldStartViewModel.phoneLinkSyncingState.value)

            // The late service binding delivers the same old Ready: it must not clear the gate.
            modularTarget.value = mac
            attachService(MutableStateFlow(ConnectionStatus.AwaitingConnection))
            assertEquals(mac, coldStartViewModel.modularScreenState.value?.address)
            assertTrue("a stale bound Ready never unlocks control", coldStartViewModel.phoneLinkBlockedState.value)
            assertTrue(coldStartViewModel.phoneLinkSyncingState.value)

            val staleListSession = requireNotNull(coldStartViewModel.modularListSessionState.value)
            val connected = requireNotNull(
                modularListActiveDevice(
                    staleListSession.address,
                    staleListSession.pilotState,
                    showOneEarbudBadge = true,
                ),
            )
            assertEquals(ActiveDeviceState.Connected, connected.state)
            val gated = requireNotNull(
                phoneLinkGatedActiveDevice(
                    address = staleListSession.address,
                    phoneLinkBlocked = coldStartViewModel.phoneLinkBlockedState.value,
                    phoneLinkSyncing = coldStartViewModel.phoneLinkSyncingState.value,
                    connected = connected,
                ),
            )
            assertEquals(ActiveDeviceState.Connecting, gated.state)
            val gatedList = DeviceListPresenter.present(
                devices = listOf(PairedDevice(mac, "SoundcoreA3954", false)),
                phoneLink = phoneLinkSignals.value,
                appControl = gated.toAppControlSnapshot(),
                lastDeviceMacAddress = mac,
            )
            assertEquals(AppControl.Connecting, gatedList.featured?.control)
            assertTrue(
                "a stale Ready never offers Open or Connect while gated",
                gatedList.featured?.tapAction == TapAction.None,
            )

            val failure = ModularPilotFailure.Timeout(ModularPilotIoStage.CONNECT)
            modularState.value = stateOf(
                sequence = 3,
                revision = 2,
                connection = ModularPilotConnection.Failed(failure, readySnapshot("A3954")),
                token = 9,
            )
            val failedSession = requireNotNull(coldStartViewModel.modularListSessionState.value)
            val failed = phoneLinkGatedActiveDevice(
                address = failedSession.address,
                phoneLinkBlocked = coldStartViewModel.phoneLinkBlockedState.value,
                phoneLinkSyncing = coldStartViewModel.phoneLinkSyncingState.value,
                connected = modularListActiveDevice(mac, failedSession.pilotState, showOneEarbudBadge = true),
            )
            val failedList = DeviceListPresenter.present(
                devices = listOf(PairedDevice(mac, "SoundcoreA3954", false)),
                phoneLink = phoneLinkSignals.value,
                appControl = failed.toAppControlSnapshot(),
            )
            assertTrue(
                "a failed recovery must still block device writes",
                coldStartViewModel.phoneLinkBlockedState.value,
            )
            assertEquals(ActiveDeviceState.Failed, failed?.state)
            assertEquals(failure.summaryRes(), failedList.featured?.failureSummaryRes)
            assertEquals(TapAction.Retry, failedList.featured?.tapAction)

            // A new Ready session clears the gate.
            modularState.value = stateOf(
                sequence = 4,
                revision = 3,
                connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
                token = 10,
                generation = 2,
            )
            assertTrue(!coldStartViewModel.phoneLinkBlockedState.value)
            assertTrue(!coldStartViewModel.phoneLinkSyncingState.value)
            assertEquals(mac, coldStartViewModel.modularListSessionState.value?.address)
        } finally {
            coldStartStore.clear()
        }
    }

    private fun stateOf(
        sequence: Long,
        revision: Long = 0,
        connection: ModularPilotConnection,
        token: Long? = null,
        targetKey: Long = 1,
        generation: Long = 1,
    ) = ModularPilotState(
        sequence = sequence,
        view = ModularPilotView(revision = revision, generation = generation, connection = connection),
        sessionToken = token?.let(::ModularSessionToken),
        targetKey = targetKey,
    )

    @Test
    fun modularSlotConfigurationReadsAndWritesTheLegacyModelKeyedRoomRows() = runBlocking {
        modularSession.value = true
        val mac = "AA:BB:CC:DD:EE:FF"
        val featuredSlots = MutableStateFlow<List<String?>>(emptyList())
        val quickSlots = MutableStateFlow<List<String?>>(emptyList())
        every { featuredSettingSlotDao.allSettingIds("SoundcoreA3954") } returns featuredSlots
        every { quickPresetSlotDao.allNames("SoundcoreA3954") } returns quickSlots
        viewModel.selectDevice(mac)
        attachService(MutableStateFlow(ConnectionStatus.AwaitingConnection))
        modularTarget.value = mac
        modularState.value = stateOf(
            sequence = 2,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
        )

        val collectorScope = CoroutineScope(Dispatchers.Unconfined)
        try {
            // The initial state is already two empty slots, before any Room emission.
            assertEquals(listOf(null, null), viewModel.modularFeaturedSettingSlots.value)
            assertEquals(listOf(null, null), viewModel.modularQuickPresetSlots.value)
            collectorScope.launch { viewModel.modularFeaturedSettingSlots.collect {} }
            collectorScope.launch { viewModel.modularQuickPresetSlots.collect {} }
            // A new profile has empty Room tables; both slots are still offered
            // as empty selections, exactly like the legacy DeviceSettingsManager.
            assertEquals(listOf(null, null), viewModel.modularFeaturedSettingSlots.value)
            assertEquals(listOf(null, null), viewModel.modularQuickPresetSlots.value)

            featuredSlots.value = listOf("batteryLevelLeft", null)
            quickSlots.value = listOf("Travel", null)
            assertEquals(listOf("batteryLevelLeft", null), viewModel.modularFeaturedSettingSlots.value)
            assertEquals(listOf("Travel", null), viewModel.modularQuickPresetSlots.value)

            viewModel.setModularFeaturedSettingSlot(1, "batteryLevelRight")
            coVerify {
                featuredSettingSlotDao.upsert(
                    FeaturedSettingSlot("SoundcoreA3954", 1, "batteryLevelRight"),
                )
            }
            verify(exactly = 1) { modularPilotSurfacePresenter.refresh() }
            viewModel.setModularFeaturedSettingSlot(0, null)
            coVerify { featuredSettingSlotDao.delete("SoundcoreA3954", 0) }
            verify(exactly = 2) { modularPilotSurfacePresenter.refresh() }
            viewModel.setModularQuickPresetSlot(0, "Night")
            coVerify { quickPresetSlotDao.upsert(QuickPresetSlot("SoundcoreA3954", 0, "Night")) }
            verify(exactly = 3) { modularPilotSurfacePresenter.refresh() }
            viewModel.setModularQuickPresetSlot(1, null)
            coVerify { quickPresetSlotDao.delete("SoundcoreA3954", 1) }
            verify(exactly = 4) { modularPilotSurfacePresenter.refresh() }

            // Removing the last stored slot keeps the two empty selections visible.
            featuredSlots.value = emptyList()
            quickSlots.value = emptyList()
            assertEquals(listOf(null, null), viewModel.modularFeaturedSettingSlots.value)
            assertEquals(listOf(null, null), viewModel.modularQuickPresetSlots.value)
        } finally {
            collectorScope.cancel()
        }
    }

    private fun readySnapshot(model: String) = fakeSnapshot(model = model).toPilotSnapshot()

    private companion object {
        /** The synthetic target address selected by [showModularReady]. */
        const val DISPLAYED_TARGET = "AA:BB:CC:DD:EE:FF"
    }

    private fun showModularReady(model: String = "A3954", token: Long = 9, generation: Long = 1) {
        modularSession.value = true
        val mac = "AA:BB:CC:DD:EE:FF"
        viewModel.selectDevice(mac)
        attachService(MutableStateFlow(ConnectionStatus.AwaitingConnection))
        modularState.value = stateOf(sequence = 1, connection = ModularPilotConnection.Connecting)
        modularTarget.value = mac
        modularState.value = stateOf(
            sequence = 2,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot(model)),
            token = token,
            generation = generation,
        )
    }

    private fun presetsOf(vararg presets: Pair<String, Long>): StoredQuickPresetsState =
        StoredQuickPresetsState.Available(
            presets.map { (name, revision) -> QuickPreset(name, emptyList(), revision) },
        )

    private fun confirmedApply(revision: Long): ModularPilotStoredPresetResult = ModularPilotStoredPresetResult(
        ModularPilotWriteOutcome.AlreadyInState(readySnapshot("A3954")),
        omittedFields = 0,
        presetRevision = revision,
    )

    private fun showModularWithPresets(name: String, revision: Long) {
        storedPresets.presetsResult = presetsOf(name to revision)
        showModularReady()
    }

    /** Applies the record the list shows now, exactly as a card composed from this state does. */
    private fun clickDisplayed(name: String) {
        val state = viewModel.modularStoredPresets.value
        val shown = requireNotNull(state.presets.firstOrNull { it.name == name }) {
            "the displayed list does not show $name"
        }
        viewModel.applyModularStoredPreset(requireNotNull(state.storedPresetTarget(shown)))
    }

    @Test
    fun appliedPresetMarkClearsOnANewGenerationOrSessionOfTheSameModel() {
        storedPresets.result = confirmedApply(4L)
        showModularWithPresets("В дороге", 4L)
        clickDisplayed("В дороге")
        assertEquals("В дороге", viewModel.modularStoredPresets.value.lastApplied)
        assertEquals(4L, viewModel.modularStoredPresets.value.lastAppliedRevision)

        // Same model and token, but a new connection generation: the old device's mark must clear.
        modularState.value = stateOf(
            sequence = 3,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
            generation = 2,
        )
        assertNull(viewModel.modularStoredPresets.value.lastApplied)
        assertNull(viewModel.modularStoredPresets.value.lastAppliedRevision)

        clickDisplayed("В дороге")
        assertEquals("В дороге", viewModel.modularStoredPresets.value.lastApplied)
        assertEquals(4L, viewModel.modularStoredPresets.value.lastAppliedRevision)
        // Same model with a new session token (another device of the same model) clears it too.
        modularState.value = stateOf(
            sequence = 4,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 10,
            generation = 1,
        )
        assertNull(viewModel.modularStoredPresets.value.lastApplied)
        assertNull(viewModel.modularStoredPresets.value.lastAppliedRevision)
    }

    @Test
    fun applyingAPresetMissingFromTheDisplayedListDoesNothing() {
        storedPresets.presetsResult = presetsOf("Другая" to 1L)
        showModularReady()

        // A card the list no longer shows: the action still carries the identity it was composed for.
        val state = viewModel.modularStoredPresets.value
        viewModel.applyModularStoredPreset(
            ModularStoredPresetActionTarget(
                model = requireNotNull(state.model),
                name = "Нет в списке",
                revision = 1L,
                sessionToken = state.sessionToken,
                generation = state.generation,
            ),
        )
        assertTrue("a preset absent from the displayed list is not applied", storedPresets.applied.isEmpty())
        assertNull(viewModel.modularStoredPresets.value.feedback)
    }

    @Test
    fun editingTheAppliedPresetClearsItsMarkAfterTheReload() = runBlocking {
        storedPresets.result = confirmedApply(1L)
        showModularWithPresets("Поездка", 1L)
        clickDisplayed("Поездка")
        assertEquals("Поездка", viewModel.modularStoredPresets.value.lastApplied)

        // Editing the applied record publishes a new stored revision; the reloaded list must clear the mark.
        storedPresets.presetsResult = presetsOf("Поездка" to 2L)
        viewModel.toggleModularStoredPresetField("Поездка", "ambientSoundMode", true)

        val state = viewModel.modularStoredPresets.value
        assertEquals(2L, state.presets.single().revision)
        assertNull(state.lastApplied)
        assertNull(state.lastAppliedRevision)
    }

    @Test
    fun editingAnotherPresetKeepsTheAppliedMark() = runBlocking {
        storedPresets.result = confirmedApply(1L)
        storedPresets.presetsResult = presetsOf("Поездка" to 1L, "Ночь" to 5L)
        showModularReady()
        clickDisplayed("Поездка")

        storedPresets.presetsResult = presetsOf("Поездка" to 1L, "Ночь" to 6L)
        viewModel.toggleModularStoredPresetField("Ночь", "ambientSoundMode", true)

        val state = viewModel.modularStoredPresets.value
        assertEquals("Поездка", state.lastApplied)
        assertEquals(1L, state.lastAppliedRevision)
        assertEquals(
            mapOf("Поездка" to 1L, "Ночь" to 6L),
            state.presets.associate { it.name to it.revision },
        )
    }

    @Test
    fun recreatingADeletedAppliedPresetDoesNotRestoreTheOldMark() = runBlocking {
        storedPresets.result = confirmedApply(1L)
        showModularWithPresets("Поездка", 1L)
        clickDisplayed("Поездка")

        storedPresets.presetsResult = StoredQuickPresetsState.Available(emptyList())
        viewModel.deleteModularStoredPreset("Поездка")
        assertNull(viewModel.modularStoredPresets.value.lastApplied)

        storedPresets.presetsResult = presetsOf("Поездка" to 3L)
        viewModel.saveModularStoredPreset("Поездка")

        val state = viewModel.modularStoredPresets.value
        assertEquals(3L, state.presets.single().revision)
        assertNull("a recreated record keeps no old applied mark", state.lastApplied)
        assertNull(state.lastAppliedRevision)
    }

    @Test
    fun aLateResultOfTheOldVersionDoesNotMarkTheEditedPreset() = runBlocking {
        storedPresets.presetsResult = presetsOf("Поездка" to 1L)
        val applyStarted = CompletableDeferred<Unit>()
        val applyResult = CompletableDeferred<ModularPilotStoredPresetResult>()
        storedPresets.applyHandler = { _, _, _ ->
            applyStarted.complete(Unit)
            applyResult.await()
        }
        showModularReady()
        clickDisplayed("Поездка")
        applyStarted.await()

        // The record changes while the old application is in flight.
        storedPresets.presetsResult = presetsOf("Поездка" to 2L)
        storedPresets.emitStoreUpdate()
        assertEquals(2L, viewModel.modularStoredPresets.value.presets.single().revision)

        // The late success belongs to the old version and must not mark the new record.
        applyResult.complete(confirmedApply(1L))

        val state = viewModel.modularStoredPresets.value
        assertNull(state.lastApplied)
        assertNull(state.lastAppliedRevision)
        assertEquals(2L, state.presets.single().revision)
    }

    @Test
    fun aConfirmedResultOfAnotherVersionDoesNotMarkTheAppliedPreset() {
        storedPresets.presetsResult = presetsOf("Поездка" to 1L)
        storedPresets.result = confirmedApply(2L)
        showModularReady()

        clickDisplayed("Поездка")

        assertNull(viewModel.modularStoredPresets.value.lastApplied)
        assertNull(viewModel.modularStoredPresets.value.lastAppliedRevision)
    }

    @Test
    fun outOfOrderResultsDoNotLetAnOlderAttemptOverwriteANewerOne() = runBlocking {
        storedPresets.presetsResult = presetsOf("Поездка" to 1L)
        val firstStarted = CompletableDeferred<Unit>()
        val secondStarted = CompletableDeferred<Unit>()
        val firstResult = CompletableDeferred<ModularPilotStoredPresetResult>()
        val secondResult = CompletableDeferred<ModularPilotStoredPresetResult>()
        var call = 0
        storedPresets.applyHandler = { _, _, _ ->
            when (call++) {
                0 -> {
                    firstStarted.complete(Unit)
                    firstResult.await()
                }

                1 -> {
                    secondStarted.complete(Unit)
                    secondResult.await()
                }

                else -> error("unexpected extra application")
            }
        }
        showModularReady()
        clickDisplayed("Поездка")
        firstStarted.await()
        clickDisplayed("Поездка")
        secondStarted.await()

        // The newer attempt completes first with a typed refusal.
        val refusal = ModularPilotStoredPresetResult(
            ModularPilotWriteOutcome.Rejected(ModularPilotRejection.STALE_STORED_PRESET),
            omittedFields = 0,
            presetRevision = 0L,
        )
        secondResult.complete(refusal)
        assertNull(viewModel.modularStoredPresets.value.lastApplied)
        assertEquals(
            ModularStoredPresetFeedback.Result("Поездка", ModularStoredPresetAction.APPLY, refusal),
            viewModel.modularStoredPresets.value.feedback,
        )

        // The older attempt arrives later with success; it must not mark or replace the newer feedback.
        firstResult.complete(confirmedApply(1L))
        assertNull(viewModel.modularStoredPresets.value.lastApplied)
        assertNull(viewModel.modularStoredPresets.value.lastAppliedRevision)
        assertEquals(
            ModularStoredPresetFeedback.Result("Поездка", ModularStoredPresetAction.APPLY, refusal),
            viewModel.modularStoredPresets.value.feedback,
        )
        assertEquals(listOf(1L, 1L), storedPresets.appliedPresetRevisions)
    }

    @Test
    fun anOlderAttemptStillInFlightKeepsANewerConfirmedResultFromMarking() = runBlocking {
        storedPresets.presetsResult = presetsOf("Поездка" to 1L)
        val firstStarted = CompletableDeferred<Unit>()
        val secondStarted = CompletableDeferred<Unit>()
        val firstResult = CompletableDeferred<ModularPilotStoredPresetResult>()
        val secondResult = CompletableDeferred<ModularPilotStoredPresetResult>()
        var call = 0
        storedPresets.applyHandler = { _, _, _ ->
            when (call++) {
                0 -> {
                    firstStarted.complete(Unit)
                    firstResult.await()
                }

                1 -> {
                    secondStarted.complete(Unit)
                    secondResult.await()
                }

                else -> error("unexpected extra application")
            }
        }
        showModularReady()
        clickDisplayed("Поездка")
        firstStarted.await()
        clickDisplayed("Поездка")
        secondStarted.await()

        // The newer attempt reports a confirmed no-op that publishes no device revision, so the older
        // attempt can still be admitted after it and leave the device holding its own values. No mark
        // may name the newer record while that older attempt is in flight.
        secondResult.complete(confirmedApply(1L))
        assertNull(
            "an older attempt in flight keeps the newer result from marking",
            viewModel.modularStoredPresets.value.lastApplied,
        )
        assertNull(viewModel.modularStoredPresets.value.lastAppliedRevision)

        // The older attempt reports afterwards; it is not allowed to mark either.
        firstResult.complete(confirmedApply(1L))
        assertNull(viewModel.modularStoredPresets.value.lastApplied)
        assertNull(viewModel.modularStoredPresets.value.lastAppliedRevision)
        assertEquals(listOf(1L, 1L), storedPresets.appliedPresetRevisions)
    }

    @Test
    fun anOlderReloadCannotPublishAListTheStoreNoLongerHolds() = runBlocking {
        val firstStarted = CompletableDeferred<Unit>()
        val firstResult = CompletableDeferred<StoredQuickPresetsState>()
        val secondStarted = CompletableDeferred<Unit>()
        val secondResult = CompletableDeferred<StoredQuickPresetsState>()
        var call = 0
        storedPresets.presetsHandler = { _ ->
            when (call++) {
                0 -> {
                    firstStarted.complete(Unit)
                    firstResult.await()
                }

                else -> {
                    secondStarted.complete(Unit)
                    secondResult.await()
                }
            }
        }
        showModularReady()
        firstStarted.await()
        storedPresets.emitStoreUpdate()
        secondStarted.await()

        // The newer reload finishes first with the edited record; the older one still holds the
        // version the store no longer confirms and must not publish it afterwards.
        secondResult.complete(presetsOf("Поездка" to 2L))
        firstResult.complete(presetsOf("Поездка" to 1L))

        assertEquals(2L, viewModel.modularStoredPresets.value.presets.single().revision)
    }

    @Test
    fun aStaleStoredPresetRefusalReloadsTheListSoTheNextAttemptUsesTheCurrentVersion() = runBlocking {
        var call = 0
        storedPresets.presetsHandler = { _ ->
            when (call++) {
                0 -> presetsOf("Поездка" to 1L)
                else -> presetsOf("Поездка" to 2L)
            }
        }
        storedPresets.result = ModularPilotStoredPresetResult(
            ModularPilotWriteOutcome.Rejected(ModularPilotRejection.STALE_STORED_PRESET),
            omittedFields = 0,
            presetRevision = 0L,
        )
        showModularReady()
        assertEquals(1L, viewModel.modularStoredPresets.value.presets.single().revision)

        // The record changed on another surface: the attempt formed from version 1 is refused.
        clickDisplayed("Поездка")
        assertNull(viewModel.modularStoredPresets.value.lastApplied)
        assertEquals(
            "the refused attempt reloads the version the store holds now",
            2L,
            viewModel.modularStoredPresets.value.presets.single().revision,
        )

        // The next attempt is formed from the current version and applies.
        storedPresets.result = confirmedApply(2L)
        clickDisplayed("Поездка")
        assertEquals("Поездка", viewModel.modularStoredPresets.value.lastApplied)
        assertEquals(2L, viewModel.modularStoredPresets.value.lastAppliedRevision)
        assertEquals(listOf(1L, 2L), storedPresets.appliedPresetRevisions)
    }

    @Test
    fun aFailedSaveKeepsTheLastReadableVersionAndItsMark() = runBlocking {
        storedPresets.result = confirmedApply(1L)
        showModularWithPresets("Поездка", 1L)
        clickDisplayed("Поездка")

        storedPresets.writeFailure = IllegalStateException("disk full")
        viewModel.saveModularStoredPreset("Поездка")

        val state = viewModel.modularStoredPresets.value
        assertEquals(
            "the previous readable version stays available after a failed save",
            listOf("Поездка" to 1L),
            state.presets.map { it.name to it.revision },
        )
        assertEquals("Поездка", state.lastApplied)
        assertEquals(1L, state.lastAppliedRevision)
        assertTrue(state.feedback is ModularStoredPresetFeedback.Failure)
    }

    @Test
    fun deletingStoredPresetClearsNotificationSlotsOfBothModelSpellings() = runBlocking {
        showModularReady()
        viewModel.deleteModularStoredPreset("В дороге")
        coVerify(exactly = 1) { quickPresetSlotDao.deleteByName("SoundcoreA3954", "В дороге") }
        coVerify(exactly = 1) { quickPresetSlotDao.deleteByName("A3954", "В дороге") }
        verify(exactly = 1) { modularPilotSurfacePresenter.refresh() }
        assertEquals(
            ModularStoredPresetAction.DELETE,
            (viewModel.modularStoredPresets.value.feedback as ModularStoredPresetFeedback.Result).action,
        )
    }

    @Test
    fun aFailedNotificationSlotCleanupIsReportedInsteadOfSwallowed() = runBlocking {
        showModularReady()
        coEvery { quickPresetSlotDao.deleteByName(any(), any()) } throws IllegalStateException("disk")
        viewModel.deleteModularStoredPreset("В дороге")
        verify(exactly = 1) { modularPilotSurfacePresenter.refresh() }
        assertEquals(
            ModularStoredPresetFeedback.Failure(
                "В дороге",
                ModularStoredPresetAction.DELETE,
                ModularPilotOperationError.LOCAL_STORAGE_UNAVAILABLE,
            ),
            viewModel.modularStoredPresets.value.feedback,
        )
    }

    @Test
    fun anAmbiguousConfirmationClearsThePreviousMark() = runBlocking {
        storedPresets.presetsResult = presetsOf("C" to 3L, "A" to 1L, "B" to 2L)
        storedPresets.result = confirmedApply(3L)
        showModularReady()
        clickDisplayed("C")
        assertEquals("C", viewModel.modularStoredPresets.value.lastApplied)

        // Two attempts overlap: the newer one is confirmed while the older one is still in flight,
        // so the device may end up holding the values of the older attempt.
        val a = CompletableDeferred<ModularPilotStoredPresetResult>()
        val b = CompletableDeferred<ModularPilotStoredPresetResult>()
        var call = 0
        storedPresets.applyHandler = { _, _, _ -> if (call++ == 0) a.await() else b.await() }
        clickDisplayed("A")
        clickDisplayed("B")
        b.complete(confirmedApply(2L))
        a.complete(confirmedApply(1L))

        assertEquals(listOf(3L, 1L, 2L), storedPresets.appliedPresetRevisions)
        assertNull(
            "an older mark must be cleared on ambiguous success",
            viewModel.modularStoredPresets.value.lastApplied,
        )
        assertNull(viewModel.modularStoredPresets.value.lastAppliedRevision)
    }

    @Test
    fun aConfirmedResultOfADisplacedAttemptClearsTheMarkOfARefusedNewerAttempt() = runBlocking {
        storedPresets.presetsResult = presetsOf("C" to 3L, "A" to 1L, "B" to 2L)
        storedPresets.result = confirmedApply(3L)
        showModularReady()
        clickDisplayed("C")
        assertEquals("C", viewModel.modularStoredPresets.value.lastApplied)
        assertEquals(3L, viewModel.modularStoredPresets.value.lastAppliedRevision)

        val a = CompletableDeferred<ModularPilotStoredPresetResult>()
        val b = CompletableDeferred<ModularPilotStoredPresetResult>()
        var call = 0
        storedPresets.applyHandler = { _, _, _ -> if (call++ == 0) a.await() else b.await() }
        clickDisplayed("A")
        clickDisplayed("B")

        // The newer attempt is refused, so nothing it asked for is known to be applied and the mark of C
        // would survive on its own.
        val refusal = ModularPilotStoredPresetResult(
            ModularPilotWriteOutcome.Rejected(ModularPilotRejection.STALE_REVISION),
            omittedFields = 0,
            presetRevision = 0L,
        )
        b.complete(refusal)
        assertEquals("C", viewModel.modularStoredPresets.value.lastApplied)

        // The older attempt is admitted afterwards and confirmed: the device may hold its values, so the
        // mark of C can no longer be trusted.
        a.complete(confirmedApply(1L))

        assertNull(
            "a confirmed result of a displaced attempt clears the unreliable mark",
            viewModel.modularStoredPresets.value.lastApplied,
        )
        assertNull(viewModel.modularStoredPresets.value.lastAppliedRevision)
        assertEquals(
            "the feedback stays with the newest attempt",
            ModularStoredPresetFeedback.Result("B", ModularStoredPresetAction.APPLY, refusal),
            viewModel.modularStoredPresets.value.feedback,
        )
        assertEquals(listOf(3L, 1L, 2L), storedPresets.appliedPresetRevisions)
    }

    @Test
    fun aLateRefusalOfAPreviousDeviceDoesNotInvalidateTheNewList() = runBlocking {
        showModularWithPresets("A", 1L)
        val delayed = CompletableDeferred<ModularPilotStoredPresetResult>()
        storedPresets.applyHandler = { _, _, _ -> delayed.await() }
        clickDisplayed("A")

        // Another device of another model takes over while the attempt of the first one is in flight.
        val b = CompletableDeferred<StoredQuickPresetsState>()
        var bStarted = false
        storedPresets.presetsHandler = { model ->
            if (model == "A3062") {
                bStarted = true
                b.await()
            } else {
                presetsOf("A" to 2L)
            }
        }
        modularState.value = stateOf(
            sequence = 3,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3062")),
            token = 10,
            generation = 1,
        )
        assertTrue(bStarted)

        // The late refusal of the first device must neither reload the old model nor invalidate the
        // list the new device is loading.
        delayed.complete(
            ModularPilotStoredPresetResult(
                ModularPilotWriteOutcome.Rejected(ModularPilotRejection.STALE_STORED_PRESET),
                omittedFields = 0,
                presetRevision = 0L,
            ),
        )
        b.complete(presetsOf("B" to 9L))

        assertEquals("A3062", viewModel.modularStoredPresets.value.model)
        assertEquals(listOf("B"), viewModel.modularStoredPresets.value.presets.map { it.name })
    }

    @Test
    fun aLateRefusalOfAPreviousDeviceOfTheSameModelLeavesTheNewSessionUntouched() = runBlocking {
        showModularWithPresets("A", 1L)
        val applyStarted = CompletableDeferred<Unit>()
        val delayed = CompletableDeferred<ModularPilotStoredPresetResult>()
        storedPresets.applyHandler = { _, _, _ ->
            applyStarted.complete(Unit)
            delayed.await()
        }
        clickDisplayed("A")
        applyStarted.await()

        // Another device of the same model replaces the session while the attempt is in flight.
        var reads = 0
        storedPresets.presetsHandler = { _ ->
            reads += 1
            presetsOf("A" to 1L)
        }
        modularState.value = stateOf(
            sequence = 3,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 10,
            generation = 1,
        )
        val readsAfterSwitch = reads

        delayed.complete(
            ModularPilotStoredPresetResult(
                ModularPilotWriteOutcome.Rejected(ModularPilotRejection.STALE_STORED_PRESET),
                omittedFields = 0,
                presetRevision = 0L,
            ),
        )

        val state = viewModel.modularStoredPresets.value
        assertEquals("the late refusal of the previous device starts no read", readsAfterSwitch, reads)
        assertNull(state.feedback)
        assertNull(state.lastApplied)
        assertNull(state.lastAppliedRevision)
        assertEquals(listOf("A" to 1L), state.presets.map { it.name to it.revision })
    }

    @Test
    fun anOlderStaleRefusalAfterACurrentSuccessKeepsTheMarkAndTheList() = runBlocking {
        showModularWithPresets("A", 1L)
        val firstStarted = CompletableDeferred<Unit>()
        val firstResult = CompletableDeferred<ModularPilotStoredPresetResult>()
        val confirmed = confirmedApply(1L)
        var call = 0
        storedPresets.applyHandler = { _, _, _ ->
            when (call++) {
                0 -> {
                    firstStarted.complete(Unit)
                    firstResult.await()
                }

                else -> confirmed
            }
        }
        clickDisplayed("A")
        firstStarted.await()

        // Another device of the same model takes over and applies the record itself.
        modularState.value = stateOf(
            sequence = 3,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 10,
            generation = 1,
        )
        clickDisplayed("A")
        assertEquals("A", viewModel.modularStoredPresets.value.lastApplied)
        assertEquals(1L, viewModel.modularStoredPresets.value.lastAppliedRevision)

        // The refusal of the replaced session arrives afterwards: it must not undo the mark of the
        // current session, replace its feedback or reload its list.
        var reads = 0
        storedPresets.presetsHandler = { _ ->
            reads += 1
            presetsOf("A" to 1L)
        }
        firstResult.complete(
            ModularPilotStoredPresetResult(
                ModularPilotWriteOutcome.Rejected(ModularPilotRejection.STALE_STORED_PRESET),
                omittedFields = 0,
                presetRevision = 0L,
            ),
        )

        val state = viewModel.modularStoredPresets.value
        assertEquals("A", state.lastApplied)
        assertEquals(1L, state.lastAppliedRevision)
        assertEquals(
            ModularStoredPresetFeedback.Result("A", ModularStoredPresetAction.APPLY, confirmed),
            state.feedback,
        )
        assertEquals("the late refusal starts no read", 0, reads)
    }

    @Test
    fun aRefusedAttemptDoesNotKeepANewerAttemptFromMarkingWhileTheListIsReloaded() = runBlocking {
        showModularWithPresets("A", 1L)
        val firstResult = CompletableDeferred<ModularPilotStoredPresetResult>()
        val reloadStarted = CompletableDeferred<Unit>()
        val reloadResult = CompletableDeferred<StoredQuickPresetsState>()
        var call = 0
        storedPresets.applyHandler = { _, _, _ ->
            when (call++) {
                0 -> firstResult.await()
                else -> confirmedApply(1L)
            }
        }
        storedPresets.presetsHandler = { _ ->
            reloadStarted.complete(Unit)
            reloadResult.await()
        }
        clickDisplayed("A")

        // The refused attempt reloads the list, and that read is still running when the next attempt
        // reports.
        firstResult.complete(
            ModularPilotStoredPresetResult(
                ModularPilotWriteOutcome.Rejected(ModularPilotRejection.STALE_STORED_PRESET),
                omittedFields = 0,
                presetRevision = 0L,
            ),
        )
        reloadStarted.await()

        clickDisplayed("A")

        assertEquals(
            "an attempt that already reported does not keep a newer confirmed result from marking",
            "A",
            viewModel.modularStoredPresets.value.lastApplied,
        )
        assertEquals(1L, viewModel.modularStoredPresets.value.lastAppliedRevision)

        reloadResult.complete(presetsOf("A" to 2L))
        assertEquals(2L, viewModel.modularStoredPresets.value.presets.single().revision)
    }

    @Test
    fun anOlderStaleRefusalOfTheSameSessionStartsNoRead() = runBlocking {
        showModularWithPresets("A", 1L)
        val firstStarted = CompletableDeferred<Unit>()
        val firstResult = CompletableDeferred<ModularPilotStoredPresetResult>()
        val confirmed = confirmedApply(1L)
        var call = 0
        storedPresets.applyHandler = { _, _, _ ->
            when (call++) {
                0 -> {
                    firstStarted.complete(Unit)
                    firstResult.await()
                }

                else -> confirmed
            }
        }
        clickDisplayed("A")
        firstStarted.await()
        clickDisplayed("A")

        // The refusal of the displaced attempt arrives in the same session: only the attempt identity
        // tells it from the current one, and it must not reload the list the current attempt uses.
        var reads = 0
        storedPresets.presetsHandler = { _ ->
            reads += 1
            presetsOf("A" to 1L)
        }
        firstResult.complete(
            ModularPilotStoredPresetResult(
                ModularPilotWriteOutcome.Rejected(ModularPilotRejection.STALE_STORED_PRESET),
                omittedFields = 0,
                presetRevision = 0L,
            ),
        )

        assertEquals("the refusal of the displaced attempt starts no read", 0, reads)
        assertEquals(
            ModularStoredPresetFeedback.Result("A", ModularStoredPresetAction.APPLY, confirmed),
            viewModel.modularStoredPresets.value.feedback,
        )
    }

    @Test
    fun aReadStartedBeforeADisconnectDoesNotPublishIntoTheClosedState() = runBlocking {
        showModularWithPresets("A", 1L)
        val readStarted = CompletableDeferred<Unit>()
        val readResult = CompletableDeferred<StoredQuickPresetsState>()
        var held = false
        storedPresets.presetsHandler = { _ ->
            if (!held) {
                held = true
                readStarted.complete(Unit)
                readResult.await()
            } else {
                presetsOf("A" to 2L)
            }
        }

        // A store update starts a read that is still running when the connection closes.
        storedPresets.emitStoreUpdate()
        readStarted.await()
        modularState.value = closedPilotState(sequence = 3)

        readResult.complete(presetsOf("A" to 1L))

        val state = viewModel.modularStoredPresets.value
        assertNull("the read of the closed connection publishes no model", state.model)
        assertTrue("the read of the closed connection publishes no list", state.presets.isEmpty())
    }

    @Test
    fun aStoreUpdateOfThePreviousDeviceDoesNotPublishItsListIntoTheNewOne() = runBlocking {
        showModularWithPresets("A", 1L)
        val migrationStarted = CompletableDeferred<Unit>()
        val migrationRead = CompletableDeferred<StoredQuickPresetsState>()
        var call = 0
        storedPresets.presetsHandler = { _ ->
            when (call++) {
                0 -> {
                    migrationStarted.complete(Unit)
                    migrationRead.await()
                }

                else -> presetsOf("B" to 9L)
            }
        }

        // The migration publishes the store while the first device is still shown: its read is held.
        storedPresets.emitStoreUpdate()
        migrationStarted.await()

        // Another device takes over and reads its own list.
        modularState.value = stateOf(
            sequence = 3,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3062")),
            token = 10,
            generation = 1,
        )
        assertEquals(
            listOf("B" to 9L),
            viewModel.modularStoredPresets.value.presets.map { it.name to it.revision },
        )

        // The read the migration started for the previous device must not publish afterwards.
        migrationRead.complete(presetsOf("A" to 1L))
        assertEquals(
            listOf("B" to 9L),
            viewModel.modularStoredPresets.value.presets.map { it.name to it.revision },
        )
    }

    @Test
    fun aReadOfThePreviousConnectionDoesNotPublishIntoTheReconnectedOne() = runBlocking {
        showModularWithPresets("A", 1L)
        val heldStarted = CompletableDeferred<Unit>()
        val heldResult = CompletableDeferred<StoredQuickPresetsState>()
        var held = false
        storedPresets.presetsHandler = { _ ->
            if (!held) {
                held = true
                heldStarted.complete(Unit)
                heldResult.await()
            } else {
                presetsOf("A" to 2L)
            }
        }

        // A store update starts a read that is still running when the connection is replaced.
        storedPresets.emitStoreUpdate()
        heldStarted.await()

        // The same session reconnects: the new connection generation reads its own list.
        modularState.value = stateOf(
            sequence = 3,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
            generation = 2,
        )
        assertEquals(
            listOf("A" to 2L),
            viewModel.modularStoredPresets.value.presets.map { it.name to it.revision },
        )

        // The read of the previous connection must not publish the list it read.
        heldResult.complete(presetsOf("A" to 1L))
        assertEquals(
            listOf("A" to 2L),
            viewModel.modularStoredPresets.value.presets.map { it.name to it.revision },
        )
    }

    @Test
    fun aPartiallyAppliedPresetKeepsTheMarkOfTheLastFullyAppliedRecord() = runBlocking {
        storedPresets.result = confirmedApply(1L)
        storedPresets.presetsResult = presetsOf("A" to 1L, "B" to 2L)
        showModularReady()
        clickDisplayed("A")
        assertEquals("A", viewModel.modularStoredPresets.value.lastApplied)
        assertEquals(1L, viewModel.modularStoredPresets.value.lastAppliedRevision)

        // The next record stops after some of its fields were confirmed. That is not a confirmation, so
        // the mark still names the record the session applied completely.
        val partial = ModularPilotStoredPresetResult(
            ModularPilotWriteOutcome.Failed(
                ModularPilotCommandFailure.PresetStopped(
                    confirmed = readySnapshot("A3954"),
                    reason = ModularPilotPresetStopReason.ReadBackMismatch,
                ),
            ),
            omittedFields = 0,
            presetRevision = 0L,
        )
        storedPresets.result = partial
        clickDisplayed("B")

        val state = viewModel.modularStoredPresets.value
        assertEquals("A", state.lastApplied)
        assertEquals(1L, state.lastAppliedRevision)
        assertEquals(
            ModularStoredPresetFeedback.Result("B", ModularStoredPresetAction.APPLY, partial),
            state.feedback,
        )
    }

    @Test
    fun aClickFromAnOldCardKeepsTheDisplayedRecordIdentity() = runBlocking {
        showModularWithPresets("A", 1L)
        // The card is composed from this state, and its callback keeps the snapshot it was built from.
        val displayed = viewModel.modularStoredPresets.value
        val shown = displayed.presets.single()
        val onClick = {
            viewModel.applyModularStoredPreset(requireNotNull(displayed.storedPresetTarget(shown)))
        }

        storedPresets.presetsResult = presetsOf("A" to 2L)
        storedPresets.emitStoreUpdate()
        assertEquals(2L, viewModel.modularStoredPresets.value.presets.single().revision)

        onClick()
        assertTrue(
            "an old card must not apply the record the store holds now: " + storedPresets.applied,
            storedPresets.applied.isEmpty(),
        )
        assertNull(viewModel.modularStoredPresets.value.feedback)
    }

    @Test
    fun aClickFromACardOfAReplacedSessionIsNotRun() {
        storedPresets.presetsResult = presetsOf("Поездка" to 1L)
        showModularReady()
        val displayed = viewModel.modularStoredPresets.value
        val shown = displayed.presets.single()
        val onClick = {
            viewModel.applyModularStoredPreset(requireNotNull(displayed.storedPresetTarget(shown)))
        }

        // Another device of the same model replaces the session the card was composed for.
        modularState.value = stateOf(
            sequence = 3,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 10,
            generation = 1,
        )

        onClick()
        assertTrue("a card of a replaced session is not applied", storedPresets.applied.isEmpty())
        assertNull(viewModel.modularStoredPresets.value.feedback)
    }

    @Test
    fun dismissingAnOlderCardCannotSuppressTheNextResult() = runBlocking {
        storedPresets.presetsResult = presetsOf("A" to 1L, "B" to 2L)
        storedPresets.result = confirmedApply(1L)
        showModularReady()
        clickDisplayed("A")
        val displayed = requireNotNull(viewModel.modularStoredPresets.value.feedbackAttempt)
        val delayed = CompletableDeferred<ModularPilotStoredPresetResult>()
        storedPresets.applyHandler = { _, _, _ -> delayed.await() }
        clickDisplayed("B")
        viewModel.dismissModularPresetFeedback(displayed)
        assertNull(viewModel.modularStoredPresets.value.feedback)
        val refusal = ModularPilotStoredPresetResult(
            ModularPilotWriteOutcome.Rejected(ModularPilotRejection.STALE_REVISION),
            omittedFields = 0,
            presetRevision = 0L,
        )
        delayed.complete(refusal)
        val expected = ModularStoredPresetFeedback.Result("B", ModularStoredPresetAction.APPLY, refusal)
        assertEquals(expected, viewModel.modularStoredPresets.value.feedback)
        viewModel.dismissModularPresetFeedback(displayed)
        assertEquals(expected, viewModel.modularStoredPresets.value.feedback)
    }

    @Test
    fun aDismissalOfTheFirstRefusalCannotHideAnIdenticalSecondRefusal() = runBlocking {
        showModularWithPresets("A", 1L)
        storedPresets.result = ModularPilotStoredPresetResult(
            ModularPilotWriteOutcome.Rejected(ModularPilotRejection.STALE_REVISION),
            omittedFields = 0,
            presetRevision = 0L,
        )
        clickDisplayed("A")
        val first = viewModel.modularStoredPresets.value
        clickDisplayed("A")
        val second = viewModel.modularStoredPresets.value
        assertEquals(first.feedback, second.feedback)
        viewModel.dismissModularPresetFeedback(requireNotNull(first.feedbackAttempt))
        assertEquals(second.feedback, viewModel.modularStoredPresets.value.feedback)
        viewModel.dismissModularPresetFeedback(requireNotNull(second.feedbackAttempt))
        assertNull(viewModel.modularStoredPresets.value.feedback)
    }

    @Test
    fun aLateDeleteDoesNotClearANewAppliedVersion() = runBlocking {
        showModularWithPresets("A", 1L)
        val delayed = CompletableDeferred<StoredQuickPresetsState>()
        var reads = 0
        storedPresets.presetsHandler = {
            if (reads++ == 0) delayed.await() else presetsOf("A" to 2L)
        }
        viewModel.deleteModularStoredPreset("A")
        assertEquals(1, reads)
        viewModel.saveModularStoredPreset("A")
        storedPresets.result = confirmedApply(2L)
        clickDisplayed("A")
        assertEquals(2L, viewModel.modularStoredPresets.value.lastAppliedRevision)
        delayed.complete(presetsOf())
        val after = viewModel.modularStoredPresets.value
        assertEquals(2L, after.presets.single().revision)
        assertEquals(2L, after.lastAppliedRevision)
        assertEquals("A", after.lastApplied)
        assertEquals(ModularStoredPresetAction.APPLY, (after.feedback as ModularStoredPresetFeedback.Result).action)
    }

    /**
     * A lost app session (Failed(Transport DISCONNECTED)) retires the attempt: the late result of an
     * apply started before the session ended neither restores the mark nor publishes feedback.
     *
     * A lost phone link while the session still shows Ready is a different fact and is covered by the
     * phone-link gate tests below.
     */
    @Test
    fun aLateSuccessAfterSessionLossCannotRestoreTheAppliedMark() = runBlocking {
        showModularWithPresets("A", 1L)
        val delayed = CompletableDeferred<ModularPilotStoredPresetResult>()
        storedPresets.applyHandler = { _, _, _ -> delayed.await() }
        clickDisplayed("A")
        loseLinkWithLastConfirmedSnapshot()
        assertNull(viewModel.modularStoredPresets.value.lastApplied)
        delayed.complete(confirmedApply(1L))
        assertNull(viewModel.modularStoredPresets.value.lastApplied)
        assertNull(viewModel.modularStoredPresets.value.lastAppliedRevision)
        assertNull(viewModel.modularStoredPresets.value.feedback)
    }

    @Test
    fun aBlockedPhoneLinkRefusesStoredPresetApplyBeforeSending() = runBlocking {
        showModularWithPresets("A", 1L)
        blockPhoneLinkForDisplayedTarget()
        assertTrue(viewModel.phoneLinkBlockedState.value)

        clickDisplayed("A")

        assertTrue("the blocked gate sends no apply to the session", storedPresets.applied.isEmpty())
        assertNull(viewModel.modularStoredPresets.value.lastApplied)
        assertNull(viewModel.modularStoredPresets.value.lastAppliedRevision)
        assertNull(viewModel.modularStoredPresets.value.feedback)
    }

    @Test
    fun aBlockedPhoneLinkRefusesStoredPresetSaveToggleAndDeleteBeforeSending() = runBlocking {
        showModularWithPresets("A", 1L)
        blockPhoneLinkForDisplayedTarget()

        viewModel.saveModularStoredPreset("A")
        viewModel.toggleModularStoredPresetField("A", "ambientSoundMode", true)
        viewModel.deleteModularStoredPreset("A")

        assertTrue("save never reaches the library", storedPresets.saved.isEmpty())
        assertTrue("toggle never reaches the library", storedPresets.toggled.isEmpty())
        assertTrue("delete never reaches the library", storedPresets.deleted.isEmpty())
        assertNull(viewModel.modularStoredPresets.value.feedback)
        verify(exactly = 0) { modularPilotSurfacePresenter.refresh() }
    }

    @Test
    fun anApplyReturningAfterAPhoneLinkLossIsPresentedAsUnconfirmed() = runBlocking {
        showModularWithPresets("A", 1L)
        every { modularCoordinator.activeTargetAddress() } returns DISPLAYED_TARGET
        val delayed = CompletableDeferred<ModularPilotStoredPresetResult>()
        storedPresets.applyHandler = { _, _, _ -> delayed.await() }
        clickDisplayed("A")
        blockPhoneLinkForDisplayedTarget()
        assertTrue(viewModel.phoneLinkBlockedState.value)

        delayed.complete(confirmedApply(1L))

        val after = viewModel.modularStoredPresets.value
        assertNull(after.lastApplied)
        assertNull(after.lastAppliedRevision)
        val feedback = after.feedback as? ModularStoredPresetFeedback.Result
        assertNotNull("the late result is still reported, but not as success", feedback)
        assertEquals(
            ModularPilotWriteOutcome.Failed(ModularPilotCommandFailure.Unconfirmed),
            feedback?.result?.outcome,
        )
        assertEquals(0L, feedback?.result?.presetRevision)
    }

    @Test
    fun aStoreWriteReturningAfterAPhoneLinkLossIsPresentedAsUnconfirmed() = runBlocking {
        showModularWithPresets("A", 1L)
        every { modularCoordinator.activeTargetAddress() } returns DISPLAYED_TARGET
        val delayed = CompletableDeferred<ModularWriteResult>()
        storedPresets.writeHandler = { delayed.await() }
        viewModel.saveModularStoredPreset("A")
        blockPhoneLinkForDisplayedTarget()
        assertTrue(viewModel.phoneLinkBlockedState.value)

        delayed.complete(ModularWriteResult.Applied(fakeSnapshot()))

        val after = viewModel.modularStoredPresets.value
        val feedback = after.feedback as? ModularStoredPresetFeedback.Result
        assertNotNull("the late result is still reported, but not as success", feedback)
        assertEquals(
            ModularPilotWriteOutcome.Failed(ModularPilotCommandFailure.Unconfirmed),
            feedback?.result?.outcome,
        )
        verify(exactly = 0) { modularPilotSurfacePresenter.refresh() }
    }

    @Test
    fun deletingAStoredPresetAcrossPhoneLinkLossStillClearsItsSlotAndReloadsTheLibrary() = runBlocking {
        val name = "Travel"
        val storedSlot = MutableStateFlow<List<String?>>(emptyList())
        every { quickPresetSlotDao.allNames("SoundcoreA3954") } returns storedSlot
        coEvery { quickPresetSlotDao.upsert(QuickPresetSlot("SoundcoreA3954", 0, name)) } coAnswers {
            storedSlot.value = listOf(name)
        }
        coEvery { quickPresetSlotDao.deleteByName("SoundcoreA3954", name) } coAnswers {
            storedSlot.value = emptyList()
        }
        showModularWithPresets(name, 1L)
        every { modularCoordinator.activeTargetAddress() } returns DISPLAYED_TARGET
        val collectorScope = CoroutineScope(Dispatchers.Unconfined)
        try {
            collectorScope.launch { viewModel.modularQuickPresetSlots.collect {} }
            viewModel.setModularQuickPresetSlot(0, name)
            assertEquals(listOf(name, null), viewModel.modularQuickPresetSlots.value)

            val delayed = CompletableDeferred<ModularWriteResult>()
            storedPresets.writeHandler = { delayed.await() }
            viewModel.deleteModularStoredPreset(name)
            storedPresets.presetsResult = StoredQuickPresetsState.Available(emptyList())
            blockPhoneLinkForDisplayedTarget()
            delayed.complete(ModularWriteResult.Applied(fakeSnapshot()))

            assertEquals(emptyList<String>(), viewModel.modularStoredPresets.value.presets.map { it.name })
            assertEquals(listOf(null, null), viewModel.modularQuickPresetSlots.value)
            coVerify(exactly = 1) { quickPresetSlotDao.deleteByName("SoundcoreA3954", name) }
            verify(exactly = 2) { modularPilotSurfacePresenter.refresh() }
            val outcome = (viewModel.modularStoredPresets.value.feedback as? ModularStoredPresetFeedback.Result)
                ?.result?.outcome
            assertEquals(ModularPilotWriteOutcome.Failed(ModularPilotCommandFailure.Unconfirmed), outcome)

            phoneLinkSignals.value = PhoneLinkSignals(BluetoothAccess.Ready)
            modularState.value = stateOf(
                sequence = 4,
                revision = 2,
                connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
                token = 10,
            )
            storedPresets.writeHandler = null
            storedPresets.presetsResult = presetsOf(name to 3L)
            viewModel.saveModularStoredPreset(name)
            assertEquals(3L, viewModel.modularStoredPresets.value.presets.single().revision)
            assertEquals(listOf(null, null), viewModel.modularQuickPresetSlots.value)
        } finally {
            collectorScope.cancel()
        }
    }

    @Test
    fun aRetiredAttemptCannotBlockOrClearANewMarkAfterRecovery() = runBlocking {
        storedPresets.presetsResult = presetsOf("A" to 1L, "B" to 2L)
        showModularReady()
        val delayed = CompletableDeferred<ModularPilotStoredPresetResult>()
        storedPresets.applyHandler = { _, _, _ -> delayed.await() }
        clickDisplayed("A")
        loseLinkWithLastConfirmedSnapshot()
        modularState.value = stateOf(
            sequence = 4,
            revision = 3,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
        )
        storedPresets.applyHandler = { _, _, _ -> confirmedApply(2L) }
        clickDisplayed("B")
        val recovered = viewModel.modularStoredPresets.value
        assertEquals("B", recovered.lastApplied)
        assertEquals(2L, recovered.lastAppliedRevision)
        delayed.complete(confirmedApply(1L))
        assertEquals(recovered, viewModel.modularStoredPresets.value)
    }

    /** Models a confirmed physical phone-link loss while the modular session still shows Ready. */
    private fun blockPhoneLinkForDisplayedTarget() {
        every { modularCoordinator.activeTargetAddress() } returns DISPLAYED_TARGET
        phoneLinkSignals.value = PhoneLinkSignals(
            access = BluetoothAccess.Ready,
            profileAddresses = setOf(DISPLAYED_TARGET),
            aclAddresses = setOf(DISPLAYED_TARGET),
            disconnectedAddresses = setOf(DISPLAYED_TARGET),
        )
    }

    private fun loseLinkWithLastConfirmedSnapshot() {
        modularState.value = stateOf(
            sequence = 3,
            revision = 2,
            connection = ModularPilotConnection.Failed(
                failure = com.oppzippy.openscq30.features.modular.ModularPilotFailure.Transport(
                    stage = ModularPilotIoStage.RECEIVE,
                    failure = ModularPilotTransportFailure.DISCONNECTED,
                ),
                lastConfirmed = readySnapshot("A3954"),
            ),
            token = 9,
            generation = 1,
        )
        assertTrue(viewModel.modularScreenState.value?.pilotState?.view?.connection is ModularPilotConnection.Failed)
    }
}
