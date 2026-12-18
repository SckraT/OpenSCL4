package com.oppzippy.openscq30.ui

import android.content.Intent
import android.content.ServiceConnection
import android.util.Log
import androidx.lifecycle.ViewModelStore
import com.oppzippy.openscq30.OpenSCQ30Application
import com.oppzippy.openscq30.android.IntentFactory
import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import com.oppzippy.openscq30.features.equalizer.storage.LegacyEqualizerProfileDao
import com.oppzippy.openscq30.features.modular.FakeStoredQuickPresetLibrary
import com.oppzippy.openscq30.features.modular.ModularDeviceService
import com.oppzippy.openscq30.features.modular.ModularPilotConnection
import com.oppzippy.openscq30.features.modular.ModularPilotIoStage
import com.oppzippy.openscq30.features.modular.ModularPilotOperationError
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
import com.oppzippy.openscq30.features.modular.toPilotSnapshot
import com.oppzippy.openscq30.features.preferences.Preferences
import com.oppzippy.openscq30.features.soundcoredevice.service.ConnectionStatus
import com.oppzippy.openscq30.features.soundcoredevice.service.DeviceConnectionManager
import com.oppzippy.openscq30.features.soundcoredevice.service.DeviceService
import com.oppzippy.openscq30.features.statusnotification.storage.FeaturedSettingSlot
import com.oppzippy.openscq30.features.statusnotification.storage.FeaturedSettingSlotDao
import com.oppzippy.openscq30.features.statusnotification.storage.QuickPresetSlot
import com.oppzippy.openscq30.features.statusnotification.storage.QuickPresetSlotDao
import com.oppzippy.openscq30.lib.bindings.OpenScq30Device
import com.oppzippy.openscq30.lib.bindings.SessionFailureReason
import com.oppzippy.openscq30.lib.wrapper.QuickPreset
import com.oppzippy.openscq30.test.MainDispatcherRule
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
    private val binding = slot<ServiceConnection>()

    @Before
    fun setUp() {
        application = mockk(relaxed = true)
        intent = mockk(relaxed = true)
        disconnectIntent = mockk(relaxed = true)
        val intentFactory = mockk<IntentFactory>()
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
        mockkObject(DeviceService.Companion)
        every { DeviceService.isRunning } returns serviceRunning.asStateFlow()
        viewModel = OpenSCQ30RootViewModel(
            session = mockk(relaxed = true),
            quickPresetSlotDao = quickPresetSlotDao,
            legacyEqualizerProfileDao = mockk<LegacyEqualizerProfileDao>(relaxed = true).also {
                every { it.all() } returns emptyFlow()
            },
            featuredSettingSlotDao = featuredSettingSlotDao,
            intentFactory = intentFactory,
            application = application,
            preferences = preferences,
            modularDeviceService = modularService,
            modularCoordinator = modularCoordinator,
            modularPilotSurfacePresenter = modularPilotSurfacePresenter,
            storedPresets = storedPresets,
            version2BreakingChangesMessage = mockk(),
        )
        store = ViewModelStore().apply { put("root", viewModel) }
    }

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

    private fun confirmedApply(revision: Long): ModularPilotStoredPresetResult =
        ModularPilotStoredPresetResult(
            ModularPilotWriteOutcome.AlreadyInState(readySnapshot("A3954")),
            omittedFields = 0,
            presetRevision = revision,
        )

    private fun showModularWithPresets(name: String, revision: Long) {
        storedPresets.presetsResult = presetsOf(name to revision)
        showModularReady()
    }

    @Test
    fun appliedPresetMarkClearsOnANewGenerationOrSessionOfTheSameModel() {
        storedPresets.result = confirmedApply(4L)
        showModularWithPresets("В дороге", 4L)
        viewModel.applyModularStoredPreset("В дороге")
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

        viewModel.applyModularStoredPreset("В дороге")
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

        viewModel.applyModularStoredPreset("Нет в списке")
        assertTrue("a preset absent from the displayed list is not applied", storedPresets.applied.isEmpty())
        assertNull(viewModel.modularStoredPresets.value.feedback)
    }

    @Test
    fun editingTheAppliedPresetClearsItsMarkAfterTheReload() = runBlocking {
        storedPresets.result = confirmedApply(1L)
        showModularWithPresets("Поездка", 1L)
        viewModel.applyModularStoredPreset("Поездка")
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
        viewModel.applyModularStoredPreset("Поездка")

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
        viewModel.applyModularStoredPreset("Поездка")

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
        viewModel.applyModularStoredPreset("Поездка")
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

        viewModel.applyModularStoredPreset("Поездка")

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
        viewModel.applyModularStoredPreset("Поездка")
        firstStarted.await()
        viewModel.applyModularStoredPreset("Поездка")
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
        viewModel.applyModularStoredPreset("Поездка")
        firstStarted.await()
        viewModel.applyModularStoredPreset("Поездка")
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
        viewModel.applyModularStoredPreset("Поездка")
        assertNull(viewModel.modularStoredPresets.value.lastApplied)
        assertEquals(
            "the refused attempt reloads the version the store holds now",
            2L,
            viewModel.modularStoredPresets.value.presets.single().revision,
        )

        // The next attempt is formed from the current version and applies.
        storedPresets.result = confirmedApply(2L)
        viewModel.applyModularStoredPreset("Поездка")
        assertEquals("Поездка", viewModel.modularStoredPresets.value.lastApplied)
        assertEquals(2L, viewModel.modularStoredPresets.value.lastAppliedRevision)
        assertEquals(listOf(1L, 2L), storedPresets.appliedPresetRevisions)
    }

    @Test
    fun aFailedSaveKeepsTheLastReadableVersionAndItsMark() = runBlocking {
        storedPresets.result = confirmedApply(1L)
        showModularWithPresets("Поездка", 1L)
        viewModel.applyModularStoredPreset("Поездка")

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
}
