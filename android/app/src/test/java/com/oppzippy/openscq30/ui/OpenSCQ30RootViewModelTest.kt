package com.oppzippy.openscq30.ui

import android.content.Intent
import android.content.ServiceConnection
import android.util.Log
import android.widget.Toast
import androidx.lifecycle.ViewModelStore
import com.oppzippy.openscq30.OpenSCQ30Application
import com.oppzippy.openscq30.R
import com.oppzippy.openscq30.android.IntentFactory
import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import com.oppzippy.openscq30.features.equalizer.storage.LegacyEqualizerProfileDao
import com.oppzippy.openscq30.features.modular.FakeStoredQuickPresetLibrary
import com.oppzippy.openscq30.features.modular.ModularDeviceService
import com.oppzippy.openscq30.features.modular.ModularPilotAction
import com.oppzippy.openscq30.features.modular.ModularPilotActionRequest
import com.oppzippy.openscq30.features.modular.ModularPilotCommandFailure
import com.oppzippy.openscq30.features.modular.ModularPilotConnection
import com.oppzippy.openscq30.features.modular.ModularPilotFailure
import com.oppzippy.openscq30.features.modular.ModularPilotIoStage
import com.oppzippy.openscq30.features.modular.ModularPilotOperationError
import com.oppzippy.openscq30.features.modular.ModularPilotPeer
import com.oppzippy.openscq30.features.modular.ModularPilotPeerAction
import com.oppzippy.openscq30.features.modular.ModularPilotPresetStopReason
import com.oppzippy.openscq30.features.modular.ModularPilotReadOnlyReason
import com.oppzippy.openscq30.features.modular.ModularPilotRejection
import com.oppzippy.openscq30.features.modular.ModularPilotState
import com.oppzippy.openscq30.features.modular.ModularPilotStoredPresetResult
import com.oppzippy.openscq30.features.modular.ModularPilotSurfacePresenter
import com.oppzippy.openscq30.features.modular.ModularPilotTransportFailure
import com.oppzippy.openscq30.features.modular.ModularPilotView
import com.oppzippy.openscq30.features.modular.ModularPilotWriteOutcome
import com.oppzippy.openscq30.features.modular.ModularSavedTarget
import com.oppzippy.openscq30.features.modular.ModularSessionToken
import com.oppzippy.openscq30.features.modular.SavedDevicesCatalog
import com.oppzippy.openscq30.features.modular.StoredPresetApplications
import com.oppzippy.openscq30.features.modular.StoredQuickPresetIdentities
import com.oppzippy.openscq30.features.modular.StoredQuickPresetIdentity
import com.oppzippy.openscq30.features.modular.StoredQuickPresetsState
import com.oppzippy.openscq30.features.modular.applySurfaceQuickPreset
import com.oppzippy.openscq30.features.modular.snapshot
import com.oppzippy.openscq30.features.modular.snapshot as fakeSnapshot
import com.oppzippy.openscq30.features.modular.summaryRes
import com.oppzippy.openscq30.features.modular.toPilotSnapshot
import com.oppzippy.openscq30.features.phonelink.BluetoothAccess
import com.oppzippy.openscq30.features.phonelink.PhoneLinkControlGate
import com.oppzippy.openscq30.features.phonelink.PhoneLinkMonitor
import com.oppzippy.openscq30.features.phonelink.PhoneLinkSignals
import com.oppzippy.openscq30.features.soundcoredevice.service.DeviceService
import com.oppzippy.openscq30.features.statusnotification.storage.FeaturedSettingSlot
import com.oppzippy.openscq30.features.statusnotification.storage.FeaturedSettingSlotDao
import com.oppzippy.openscq30.features.statusnotification.storage.QuickPresetSlot
import com.oppzippy.openscq30.features.statusnotification.storage.QuickPresetSlotDao
import com.oppzippy.openscq30.lib.bindings.ModularWriteResult
import com.oppzippy.openscq30.lib.bindings.clientPresetSummary
import com.oppzippy.openscq30.lib.wrapper.PairedDevice
import com.oppzippy.openscq30.lib.wrapper.QuickPreset
import com.oppzippy.openscq30.lib.wrapper.QuickPresetField
import com.oppzippy.openscq30.lib.wrapper.Setting
import com.oppzippy.openscq30.lib.wrapper.Value
import com.oppzippy.openscq30.lib.wrapper.toValue
import com.oppzippy.openscq30.test.MainDispatcherRule
import com.oppzippy.openscq30.ui.deviceselection.ActiveDeviceState
import com.oppzippy.openscq30.ui.deviceselection.AppControl
import com.oppzippy.openscq30.ui.deviceselection.ControlBadge
import com.oppzippy.openscq30.ui.deviceselection.DeviceListLabels
import com.oppzippy.openscq30.ui.deviceselection.DeviceListPresenter
import com.oppzippy.openscq30.ui.deviceselection.TapAction
import com.oppzippy.openscq30.ui.deviceselection.modularListActiveDevice
import com.oppzippy.openscq30.ui.deviceselection.toAppControlSnapshot
import com.oppzippy.openscq30.ui.utils.ToastHandler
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
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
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
    private lateinit var modularService: ModularDeviceService
    private lateinit var modularCoordinator: AutoConnectCoordinator
    private lateinit var modularPilotSurfacePresenter: ModularPilotSurfacePresenter
    private lateinit var applications: StoredPresetApplications
    private lateinit var modularState: MutableStateFlow<ModularPilotState>
    private lateinit var modularTarget: MutableStateFlow<String?>
    private lateinit var quickPresetSlotDao: QuickPresetSlotDao
    private lateinit var featuredSettingSlotDao: FeaturedSettingSlotDao
    private lateinit var storedPresets: FakeStoredQuickPresetLibrary
    private lateinit var savedDevices: SavedDevicesCatalog
    private lateinit var toastHandler: ToastHandler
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
        modularState = MutableStateFlow(closedPilotState())
        modularTarget = MutableStateFlow(null)
        modularCoordinator = mockk(relaxed = true)
        every { modularCoordinator.pilotState } returns modularState
        modularPilotSurfacePresenter = mockk(relaxed = true)
        modularService = mockk(relaxed = true)
        applications = StoredPresetApplications(modularService, modularState)
        every { modularCoordinator.presetApplications } returns applications
        quickPresetSlotDao = mockk(relaxed = true)
        featuredSettingSlotDao = mockk(relaxed = true)
        storedPresets = FakeStoredQuickPresetLibrary()
        savedDevices = mockk()
        coEvery { savedDevices.list() } returns emptyList()
        toastHandler = mockk(relaxed = true)
        serviceRunning = MutableStateFlow(false)
        phoneLinkSignals = MutableStateFlow(PhoneLinkSignals())
        mockkObject(DeviceService.Companion)
        every { DeviceService.isRunning } returns serviceRunning.asStateFlow()
        viewModel = newViewModel()
        store = ViewModelStore().apply { put("root", viewModel) }
    }

    private fun newViewModel(): OpenSCQ30RootViewModel = OpenSCQ30RootViewModel(
        quickPresetSlotDao = quickPresetSlotDao,
        legacyEqualizerProfileDao = mockk<LegacyEqualizerProfileDao>(relaxed = true).also {
            every { it.all() } returns emptyFlow()
        },
        featuredSettingSlotDao = featuredSettingSlotDao,
        intentFactory = intentFactory,
        application = application,
        phoneLinkMonitor = mockk<PhoneLinkMonitor>(relaxed = true).also {
            every { it.snapshot } returns phoneLinkSignals
        },
        modularDeviceService = modularService,
        modularCoordinator = modularCoordinator,
        modularPilotSurfacePresenter = modularPilotSurfacePresenter,
        savedDevices = savedDevices,
        storedPresets = storedPresets,
        version2BreakingChangesMessage = mockk(),
        toastHandler = toastHandler,
    )

    private fun attachService() {
        val service = mockk<DeviceService>()
        val binder = mockk<DeviceService.MyBinder>()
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
            viewModel.connectingAddress.value,
        )
        viewModel.selectDevice("aa:bb:cc:dd:ee:ff")

        verify(exactly = 1) { application.startForegroundService(any()) }
        verify(exactly = 1) { application.bindService(any(), any(), any<Int>()) }
        store.clear()
    }

    @Test
    fun repeatedSelectionWhileConnectingDoesNotRestartService() {
        viewModel.selectDevice("device")
        attachService()
        modularTarget.value = "device"
        modularState.value = stateOf(sequence = 1, connection = ModularPilotConnection.Connecting)
        assertNull(viewModel.connectingAddress.value)
        viewModel.selectDevice("device")

        verify(exactly = 1) { application.startForegroundService(any()) }
        verify(exactly = 1) { application.bindService(any(), any(), any<Int>()) }
        store.clear()
    }

    @Test
    fun switchingDevicesKeepsSingleBinding() {
        viewModel.selectDevice("first")
        attachService()
        viewModel.selectDevice("second")

        verify(exactly = 2) { application.startForegroundService(any()) }
        verify(exactly = 1) { application.bindService(any(), any(), any<Int>()) }
        verify { intent.putExtra(DeviceService.INTENT_EXTRA_MAC_ADDRESS, "second") }
        store.clear()
    }

    @Test
    fun clearingViewModelUnbindsWithoutStoppingForegroundService() {
        viewModel.selectDevice("device")
        attachService()
        store.clear()

        verify(exactly = 1) { application.unbindService(binding.captured) }
        verify(exactly = 0) { application.stopService(any()) }
        assertNull(viewModel.connectingAddress.value)
    }

    @Test
    fun removingTheActiveDeviceStopsItsServiceAndClearsRetry() {
        viewModel.selectDevice("device")
        viewModel.onDeviceUnpaired("DEVICE")
        viewModel.retryConnection("device")
        verify(exactly = 1) { application.stopService(any()) }
        verify(exactly = 1) { application.startForegroundService(any()) }
        assertNull(viewModel.connectingAddress.value)
        store.clear()
    }

    @Test
    fun removingAnotherSavedDevicePreservesTheActiveConnection() {
        viewModel.selectDevice("device")
        viewModel.onDeviceUnpaired("other")
        verify(exactly = 0) { application.stopService(any()) }
        assertEquals("device", viewModel.connectingAddress.value)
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
        attachService()
        binding.captured.onServiceDisconnected(null)

        verify(exactly = 1) { application.unbindService(any()) }
        viewModel.retryConnection("device")

        verify(exactly = 2) { application.startForegroundService(any()) }
        verify(exactly = 2) { application.bindService(any(), any(), any<Int>()) }
        verify(exactly = 2) { intent.putExtra(DeviceService.INTENT_EXTRA_MAC_ADDRESS, "device") }
        store.clear()
        verify(exactly = 2) { application.unbindService(any()) }
    }

    @Test
    fun failedBindDoesNotGetUnboundAndAllowsRetry() {
        every { application.bindService(any(), capture(binding), any<Int>()) } returns false
        viewModel.selectDevice("device")
        assertNull(viewModel.connectingAddress.value)
        viewModel.retryConnection("device")
        store.clear()

        verify(exactly = 2) { application.bindService(any(), any(), any<Int>()) }
        verify(exactly = 0) { application.unbindService(any()) }
        verify(exactly = 0) { application.stopService(any()) }
    }

    @Test
    fun deniedForegroundServiceStartReturnsToDisconnectedAndCanRetry() {
        mockkStatic(Log::class)
        try {
            every { Log.e(any(), any()) } returns 0
            every { application.startForegroundService(any()) } throws SecurityException("permission denied")

            viewModel.selectDevice("device")
            assertNull(viewModel.connectingAddress.value)
            verify { toastHandler.add(R.string.session_reason_connection_failed, Toast.LENGTH_SHORT) }

            every { application.startForegroundService(any()) } returns null
            viewModel.retryConnection("device")
            assertEquals("device", viewModel.connectingAddress.value)
            verify(exactly = 2) { application.startForegroundService(any()) }
        } finally {
            unmockkStatic(Log::class)
        }
    }

    @Test
    fun screenOnlyShowsStateOwnedByTheSelectedTarget() {
        val mac = "AA:BB:CC:DD:EE:FF"
        viewModel.selectDevice(mac)
        attachService()
        assertNull(viewModel.modularScreenState.value)

        modularState.value = stateOf(
            sequence = 1,
            connection = ModularPilotConnection.Connecting,
            savedTargetAddress = mac,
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
        verify(exactly = 1) { application.startForegroundService(any()) }
    }

    @Test
    fun aServiceStopUnbindsTheDeviceScreen() {
        serviceRunning.value = true
        val mac = "AA:BB:CC:DD:EE:FF"
        viewModel.selectDevice(mac)
        attachService()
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
        assertNull(viewModel.connectingAddress.value)
        assertNull(viewModel.modularScreenState.value)
    }

    @Test
    fun switchingSelectionDoesNotShowThePreviousDevicesSnapshotInTheNewCard() {
        val first = "AA:BB:CC:DD:EE:FF"
        val second = "11:22:33:44:55:66"
        viewModel.selectDevice(first)
        attachService()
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

        // The coordinator can publish the new campaign before the bound address is delivered.
        modularState.value = stateOf(
            sequence = 2,
            revision = 0,
            connection = ModularPilotConnection.Connecting,
            token = null,
            targetKey = 2,
            savedTargetAddress = second,
        )
        assertNull(viewModel.modularScreenState.value)
        assertEquals(second, viewModel.connectingAddress.value)

        modularTarget.value = second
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
    fun selectingTheBoundDeviceSupersedesAnUndeliveredStartForAnotherDevice() {
        val first = "AA:BB:CC:DD:EE:FF"
        val second = "11:22:33:44:55:66"
        viewModel.selectDevice(first)
        attachService()
        modularTarget.value = first
        modularState.value = stateOf(
            sequence = 1,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
            targetKey = 1,
        )
        val oldCard = requireNotNull(viewModel.modularScreenState.value)
        assertFalse(oldCard.pilotState.toString().contains(first, ignoreCase = true))

        viewModel.selectDevice(second)
        viewModel.selectDevice(second)
        assertEquals(second, viewModel.connectingAddress.value)
        assertNull(viewModel.modularScreenState.value)
        verify(exactly = 1) { intent.putExtra(DeviceService.INTENT_EXTRA_MAC_ADDRESS, second) }

        viewModel.retryModularConnection(oldCard)
        viewModel.setModularPeerAction(
            oldCard.pilotState,
            ModularPilotPeer(1, connected = false),
            ModularPilotPeerAction.FORGET,
        )
        verify(exactly = 0) { modularCoordinator.requestSessionOpen(any()) }
        coVerify(exactly = 0) { modularService.writePeer(any(), any(), any(), any()) }

        // The binding still reports the first device. Returning to it must submit a superseding start.
        viewModel.selectDevice(first)
        viewModel.selectDevice(first.lowercase())
        assertEquals(first, viewModel.connectingAddress.value)
        assertNull(viewModel.modularScreenState.value)
        verify(exactly = 2) { intent.putExtra(DeviceService.INTENT_EXTRA_MAC_ADDRESS, first) }
        verify(exactly = 3) { application.startForegroundService(any()) }
        verify(exactly = 1) { application.bindService(any(), any(), any<Int>()) }

        // The second request can already have reached the service by the time the new start arrives.
        modularTarget.value = second
        modularState.value = stateOf(
            sequence = 2,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3062")),
            token = 10,
            targetKey = 2,
        )
        assertNull(viewModel.modularScreenState.value)
        assertEquals(first, viewModel.connectingAddress.value)

        // The address returns to the first device while the last confirmed state is still for the second.
        modularTarget.value = first
        assertNull(viewModel.modularScreenState.value)
        assertEquals(first, viewModel.connectingAddress.value)

        modularState.value = stateOf(
            sequence = 3,
            connection = ModularPilotConnection.Failed(
                failure = ModularPilotFailure.Timeout(ModularPilotIoStage.RECEIVE),
                lastConfirmed = readySnapshot("A3062"),
            ),
            token = 10,
            targetKey = 2,
            savedTargetAddress = second,
        )
        assertNull(viewModel.modularScreenState.value)
        assertEquals(first, viewModel.connectingAddress.value)

        modularState.value = stateOf(
            sequence = 4,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3062")),
            token = 10,
            targetKey = 2,
            savedTargetAddress = null,
        )
        assertNull("an unattributed snapshot cannot belong to the selected card", viewModel.modularScreenState.value)
        assertEquals(first, viewModel.connectingAddress.value)

        modularState.value = stateOf(
            sequence = 5,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 11,
            targetKey = 3,
        )
        assertEquals(first, viewModel.modularScreenState.value?.address)
        assertEquals(ModularSessionToken(11), viewModel.modularScreenState.value?.pilotState?.sessionToken)
        assertNull(viewModel.connectingAddress.value)
    }

    @Test
    fun aNewSequenceFromTheOldSessionAfterTheTargetChangeIsNotShownForTheNewDevice() {
        val first = "AA:BB:CC:DD:EE:FF"
        val second = "11:22:33:44:55:66"
        viewModel.selectDevice(first)
        attachService()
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
            savedTargetAddress = first,
        )
        assertNull(viewModel.modularScreenState.value)
        assertEquals(second, viewModel.connectingAddress.value)

        modularState.value = stateOf(
            sequence = 3,
            connection = ModularPilotConnection.Failed(
                failure = ModularPilotFailure.Timeout(ModularPilotIoStage.RECEIVE),
                lastConfirmed = readySnapshot("A3954"),
            ),
            token = 9,
            targetKey = 1,
            savedTargetAddress = first,
        )
        assertNull(viewModel.modularScreenState.value)
        assertEquals(
            "a late failure from the old target leaves the replacement pending",
            second,
            viewModel.connectingAddress.value,
        )

        modularState.value = stateOf(
            sequence = 4,
            revision = 0,
            connection = ModularPilotConnection.Connecting,
            token = null,
            targetKey = 2,
        )
        assertEquals(second, viewModel.modularScreenState.value?.address)
        assertNull(viewModel.connectingAddress.value)
        assertNull(viewModel.modularScreenState.value?.pilotState?.snapshot())

        modularState.value = stateOf(
            sequence = 5,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3062")),
            token = 10,
            targetKey = 2,
        )
        assertEquals("A3062", viewModel.modularScreenState.value?.pilotState?.snapshot()?.model)
    }

    @Test
    fun retryingAFailedModularSessionUsesTheCoordinatorWithTheDisplayedRevision() {
        val mac = "AA:BB:CC:DD:EE:FF"
        viewModel.selectDevice(mac)
        attachService()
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

        viewModel.retryModularConnection(requireNotNull(viewModel.modularScreenState.value))

        verify(exactly = 1) { modularCoordinator.requestSessionOpen(expectedRevision = 3L) }
        verify(exactly = 1) { application.startForegroundService(any()) }
    }

    @Test
    fun retryAfterNotificationDisconnectStartsTheDeviceAdoptedWithoutASelection() {
        val mac = "AA:BB:CC:DD:EE:FF"
        serviceRunning.value = true
        attachService()
        modularTarget.value = mac
        val ready = stateOf(
            sequence = 2,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
        )
        modularState.value = ready
        assertEquals(mac, viewModel.modularScreenState.value?.address)
        verify(exactly = 0) { application.startForegroundService(any()) }

        modularState.value = ready.copy(
            sequence = 3,
            view = ready.view.copy(connection = ModularPilotConnection.Closed),
            sessionToken = null,
        )
        serviceRunning.value = false
        assertNull(viewModel.modularScreenState.value)

        viewModel.retryConnection("11:22:33:44:55:66")
        verify(exactly = 0) { application.startForegroundService(any()) }
        viewModel.retryConnection(mac)

        verify(exactly = 1) { application.startForegroundService(any()) }
        verify(exactly = 1) { intent.putExtra(DeviceService.INTENT_EXTRA_MAC_ADDRESS, mac) }
    }

    @Test
    fun retryFromRestoredNavigationStartsTheSavedDeviceInANewProcess() {
        val mac = "AA:BB:CC:DD:EE:FF"
        coEvery { savedDevices.list() } returns listOf(PairedDevice(mac, "SoundcoreA3954", false))
        assertNull(viewModel.modularScreenState.value)

        // A recreated activity restores the requested address, with no bound or live session yet.
        viewModel.retryConnection(mac)

        verify(exactly = 1) { application.startForegroundService(any()) }
        verify(exactly = 1) { intent.putExtra(DeviceService.INTENT_EXTRA_MAC_ADDRESS, mac) }
    }

    @Test
    fun restoredRetryCannotStartADeviceForgottenDuringTheCatalogRead() {
        val mac = "AA:BB:CC:DD:EE:FF"
        val catalogRead = CompletableDeferred<List<PairedDevice>>()
        coEvery { savedDevices.list() } coAnswers { catalogRead.await() }

        viewModel.retryConnection(mac)
        viewModel.retryConnection(mac.lowercase())
        coVerify(exactly = 1) { savedDevices.list() }
        assertEquals(
            "the restored screen shows progress during the saved-device read",
            mac,
            viewModel.connectingAddress.value,
        )
        viewModel.onDeviceUnpaired(mac)
        assertNull(viewModel.connectingAddress.value)

        catalogRead.complete(listOf(PairedDevice(mac, "SoundcoreA3954", false)))
        verify(exactly = 0) { application.startForegroundService(any()) }
    }

    @Test
    fun retryStartsTheSavedDeviceWhenCloseOvertakesASelectionOfItsFailedSession() {
        val mac = "AA:BB:CC:DD:EE:FF"
        viewModel.selectDevice(mac)
        attachService()
        modularTarget.value = mac
        val failed = stateOf(
            sequence = 4,
            connection = ModularPilotConnection.Failed(
                failure = ModularPilotFailure.Timeout(ModularPilotIoStage.RECEIVE),
                lastConfirmed = readySnapshot("A3954"),
            ),
            token = 9,
        )
        modularState.value = failed

        // The list requests retry at this revision. Close wins the coordinator queue, so the
        // retry of the old revision opens nothing and Closed still belongs to the same selection.
        viewModel.selectDevice(mac)
        verify(exactly = 1) { modularCoordinator.requestSessionOpen(expectedRevision = failed.sequence) }
        modularState.value = failed.copy(
            sequence = 5,
            view = failed.view.copy(connection = ModularPilotConnection.Closed),
            sessionToken = null,
        )

        viewModel.retryConnection(mac)

        verify(exactly = 2) { application.startForegroundService(any()) }
        verify(exactly = 2) { intent.putExtra(DeviceService.INTENT_EXTRA_MAC_ADDRESS, mac) }
    }

    @Test
    fun retryingAReconnectingModularSessionRequestsAReopenBoundToTheDisplayedRevision() {
        val mac = "AA:BB:CC:DD:EE:FF"
        viewModel.selectDevice(mac)
        attachService()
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

        assertEquals("A3954", viewModel.modularScreenState.value?.pilotState?.snapshot()?.model)
        viewModel.selectDevice(mac)
        verify(exactly = 1) { application.startForegroundService(any()) }
        verify(exactly = 0) { application.unbindService(any()) }

        viewModel.retryModularConnection(requireNotNull(viewModel.modularScreenState.value))

        verify(exactly = 1) { modularCoordinator.requestSessionReopen(expectedRevision = 5L) }
        verify(exactly = 0) { modularCoordinator.requestSessionOpen(any()) }
        store.clear()
    }

    @Test
    fun openingAndRetryingAnAmbiguousD1202ReopensTheSessionWithoutJoiningIt() {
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
        viewModel = newViewModel()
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
        attachService()
        modularTarget.value = mac
        // A manual open from an unbound Activity republishes the live campaign, without reopening it.
        modularState.value = modularState.value.copy(sequence = 5L, targetKey = 2L)
        assertEquals(connection, viewModel.modularScreenState.value?.pilotState?.view?.connection)
        viewModel.retryModularConnection(requireNotNull(viewModel.modularScreenState.value))

        verify(exactly = 1) { modularCoordinator.requestSessionReopen(expectedRevision = 5L) }
        verify(exactly = 0) { modularCoordinator.requestSessionOpen(any()) }
    }

    @Test
    fun retryingAReadySessionWithAnUnresolvedPeerReadRequestsAFreshSession() {
        val mac = "AA:BB:CC:DD:EE:FF"
        viewModel.selectDevice(mac)
        attachService()
        modularTarget.value = mac
        val state = stateOf(
            sequence = 5,
            revision = 2,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
        )
        modularState.value = state.copy(view = state.view.copy(peerReadRequiresReconnect = true))

        viewModel.retryModularConnection(requireNotNull(viewModel.modularScreenState.value))

        verify(exactly = 1) { modularCoordinator.requestSessionReopen(expectedRevision = 5L) }
        verify(exactly = 0) { modularCoordinator.requestSessionOpen(any()) }
    }

    @Test
    fun anOldSourcesRetryNeverTargetsTheReplacementDevice() {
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
        attachService()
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
    fun controlsFromThePreviousTargetCannotWriteToItsReplacement() {
        val first = "AA:BB:CC:DD:EE:FF"
        val second = "11:22:33:44:55:66"
        viewModel.selectDevice(first)
        attachService()
        modularTarget.value = first
        modularState.value = stateOf(
            sequence = 1,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
        )
        val oldCard = requireNotNull(viewModel.modularScreenState.value)

        viewModel.selectDevice(second)
        modularTarget.value = second
        modularState.value = stateOf(
            sequence = 2,
            revision = 2,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 10,
            targetKey = 2,
        )
        val replacement = requireNotNull(viewModel.modularScreenState.value)
        assertEquals(second, replacement.address)
        val mode = Value.StringValue("Normal")
        val settings = listOf("ambientSoundMode" to mode)

        viewModel.setModularSettingValues(oldCard, settings)
        viewModel.setModularLiveEqualizer(oldCard, List(8) { 0.toShort() })

        coVerify(exactly = 0) { modularService.writeSetting(any(), any(), any(), any()) }
        coVerify(exactly = 0) { modularService.setEqualizerLive(any(), any(), any()) }
        assertTrue(viewModel.modularPendingWrites.value.isEmpty())

        val token = ModularSessionToken(10)
        coEvery { modularService.writeSetting("ambientSoundMode", mode, 2, token) } returns
            ModularWriteResult.Applied(fakeSnapshot())
        viewModel.setModularSettingValues(replacement, settings)
        coVerify(exactly = 1) { modularService.writeSetting("ambientSoundMode", mode, 2, token) }
    }

    @Test
    fun thePhoneLinkGateBlocksRealDeviceWrites() {
        val mac = "AA:BB:CC:DD:EE:FF"
        every { modularCoordinator.activeTargetAddress() } returns mac
        phoneLinkSignals.value = PhoneLinkSignals(BluetoothAccess.Off)
        viewModel.selectDevice(mac)
        attachService()
        modularTarget.value = mac
        modularState.value = stateOf(
            sequence = 2,
            revision = 1,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
        )

        assertTrue(viewModel.phoneLinkBlockedState.value)
        viewModel.setModularSettingValues(
            requireNotNull(viewModel.modularScreenState.value),
            listOf("ambientSoundMode" to Value.StringValue("Normal")),
        )
        assertTrue(viewModel.modularPendingWrites.value.isEmpty())
        assertNull(viewModel.modularWriteFeedback.value)
        store.clear()
    }

    @Test
    fun theRootGateAgreesWithTheOtherOwnersOnTheSameSharedState() {
        val mac = "AA:BB:CC:DD:EE:FF"
        every { modularCoordinator.activeTargetAddress() } returns mac
        phoneLinkSignals.value = PhoneLinkSignals(
            access = BluetoothAccess.Ready,
            profileAddresses = setOf(mac),
            aclAddresses = setOf(mac),
        )
        viewModel.selectDevice(mac)
        attachService()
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
        val mac = "AA:BB:CC:DD:EE:FF"
        every { modularCoordinator.activeTargetAddress() } returns null
        phoneLinkSignals.value = PhoneLinkSignals(BluetoothAccess.Off)
        viewModel.selectDevice(mac)
        attachService()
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
        val mac = "AA:BB:CC:DD:EE:FF"
        every { modularCoordinator.activeTargetAddress() } returns mac
        phoneLinkSignals.value = PhoneLinkSignals(BluetoothAccess.Ready)
        viewModel.selectDevice(mac)
        attachService()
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
    fun selectingTheActiveDeviceAdoptsItsSessionWithoutStartingAnotherOpen() {
        val mac = "AA:BB:CC:DD:EE:FF"
        viewModel.selectDevice(mac)
        attachService()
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
    fun aServiceForAnotherTargetCannotSatisfyAPendingSelection() {
        viewModel.selectDevice("11:22:33:44:55:66")
        attachService()
        modularTarget.value = "AA:BB:CC:DD:EE:FF"
        modularState.value = stateOf(
            sequence = 4,
            revision = 3,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
        )

        assertNull(viewModel.modularScreenState.value)
    }

    @Test
    fun forgettingTheAdoptedModularTargetWithoutASelectionStopsTheService() {
        val activeModular = "AA:BB:CC:DD:EE:FF"
        serviceRunning.value = true
        attachService()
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

        verify(exactly = 0) { application.startForegroundService(any()) }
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
        viewModel.selectDevice(mac)
        attachService()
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
        viewModel.selectDevice(savedMac)
        attachService()
        modularTarget.value = savedMac
        every { modularCoordinator.activeTargetAddress() } returns activeMac
        modularState.value = stateOf(
            sequence = 4,
            revision = 3,
            connection = ModularPilotConnection.Ready(readySnapshot("A3954")),
            token = 9,
            savedTargetAddress = activeMac,
        )

        assertNull("the bound address cannot claim a different campaign", viewModel.modularScreenState.value)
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

        val coldStartViewModel = newViewModel()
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

        val unboundViewModel = newViewModel()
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

        val lateViewModel = newViewModel()
        val lateStore = ViewModelStore().apply { put("late-root", lateViewModel) }
        try {
            assertNull(lateViewModel.modularScreenState.value)
            assertEquals(mac, lateViewModel.modularListSessionState.value?.address)

            modularTarget.value = mac
            attachService()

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

        val coldStartViewModel = newViewModel()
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
    fun anUnboundSelectionLeavesConnectingWhenTheCoordinatorFails() {
        val mac = "AA:BB:CC:DD:EE:FF"
        viewModel.selectDevice(mac)
        assertTrue(
            "the tap shows Connecting while the attempt is pending",
            viewModel.connectingAddress.value != null,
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
            savedTargetAddress = mac,
        )

        assertNull("the card leaves Connecting when the coordinator window expires", viewModel.connectingAddress.value)
        assertNull(viewModel.modularListSessionState.value)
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

        val coldStartViewModel = newViewModel()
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
            attachService()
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
        savedTargetAddress: String? = modularTarget.value ?: modularCoordinator.activeTargetAddress(),
    ) = ModularPilotState(
        sequence = sequence,
        view = ModularPilotView(revision = revision, generation = generation, connection = connection),
        sessionToken = token?.let(::ModularSessionToken),
        targetKey = targetKey,
        savedTarget = savedTargetAddress?.let(::ModularSavedTarget),
    )

    @Test
    fun modularSlotConfigurationReadsAndWritesTheLegacyModelKeyedRoomRows() = runBlocking {
        val mac = "AA:BB:CC:DD:EE:FF"
        val featuredSlots = MutableStateFlow<List<String?>>(emptyList())
        val quickSlots = MutableStateFlow<List<String?>>(emptyList())
        every { featuredSettingSlotDao.allSettingIds("SoundcoreA3954") } returns featuredSlots
        every { quickPresetSlotDao.allNames("SoundcoreA3954") } returns quickSlots
        viewModel.selectDevice(mac)
        attachService()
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
            // as empty selections.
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
        val mac = "AA:BB:CC:DD:EE:FF"
        viewModel.selectDevice(mac)
        attachService()
        applications.publish { stateOf(sequence = it, connection = ModularPilotConnection.Connecting) }
        modularTarget.value = mac
        publishReady(token = token, model = model, generation = generation)
    }

    private fun publishReady(token: Long, model: String = "A3954", generation: Long = 1, revision: Long = 1) {
        applications.publish {
            stateOf(
                sequence = it,
                revision = revision,
                connection = ModularPilotConnection.Ready(readySnapshot(model)),
                token = token,
                generation = generation,
            )
        }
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

    private fun displayedTarget(name: String): ModularStoredPresetActionTarget {
        val state = viewModel.modularStoredPresets.value
        return requireNotNull(state.storedPresetTarget(state.presets.single { it.name == name }))
    }

    private fun clickDisplayed(name: String) = viewModel.applyModularStoredPreset(displayedTarget(name))

    @Test
    fun replacingThePresetWhileTheDialogIsOpenRefusesBothOldActionsWithoutClearingSlots() = runBlocking {
        showModularWithPresets("Работа", 7L)
        val old = displayedTarget("Работа")
        storedPresets.presetsResult = presetsOf("Работа" to 8L)
        storedPresets.emitStoreUpdate()
        storedPresets.result = confirmedApply(8L)
        clickDisplayed("Работа")

        viewModel.toggleModularStoredPresetField(old, "ambientSoundMode", true)
        viewModel.deleteModularStoredPreset(old)
        val current = viewModel.modularStoredPresets.value
        assertEquals(8L, current.lastAppliedRevision)
        assertEquals(8L, current.presets.single().revision)
        assertEquals(
            ModularPilotWriteOutcome.Rejected(ModularPilotRejection.STALE_STORED_PRESET),
            (current.feedback as ModularStoredPresetFeedback.Result).result.outcome,
        )
        assertTrue(storedPresets.toggled.isEmpty())
        assertTrue(storedPresets.deleted.isEmpty())
        coVerify(exactly = 0) { quickPresetSlotDao.deleteByName(any(), any()) }
    }

    private suspend fun applyFromNotification(name: String, revision: Long): ModularPilotStoredPresetResult? {
        val shown = modularState.value
        val request = ModularPilotActionRequest(
            action = ModularPilotAction.QUICK_PRESET,
            sequence = shown.sequence,
            processId = "test",
            sessionGeneration = shown.sessionToken?.generation,
            viewRevision = shown.view.revision,
            presetModel = "A3954",
            presetName = name,
            presetRevision = revision,
        )
        return applySurfaceQuickPreset(request, storedPresets, applications)
    }

    @Test
    fun callbacksOfTwoOverlappingApplicationsCannotEstablishDeviceOrder() = runBlocking {
        storedPresets.presetsResult = presetsOf("A" to 1L, "B" to 2L)
        val screen = CompletableDeferred<ModularPilotStoredPresetResult>()
        val notification = CompletableDeferred<ModularPilotStoredPresetResult>()
        storedPresets.applyHandler = { _, name, _ -> if (name == "A") screen.await() else notification.await() }
        showModularReady()
        clickDisplayed("A")
        val response = async(start = CoroutineStart.UNDISPATCHED) { applyFromNotification("B", 2L) }

        // Two confirmed no-ops can share a device revision. Callback order does not prove execution order.
        screen.complete(confirmedApply(1L))
        notification.complete(confirmedApply(2L))
        assertEquals(confirmedApply(2L), response.await())
        assertNull(modularState.value.lastAppliedPreset)
        assertNull(viewModel.modularStoredPresets.value.lastApplied)

        // A later uncontested action establishes a fresh mark.
        storedPresets.applyHandler = { _, _, revision -> confirmedApply(revision) }
        clickDisplayed("A")
        assertEquals("A", viewModel.modularStoredPresets.value.lastApplied)
    }

    @Test
    fun receiptCannotMoveTheMarkAndATargetChangeRetiresTheNotificationEvenWithTheSameToken() = runBlocking {
        storedPresets.presetsResult = presetsOf("A" to 1L, "B" to 2L)
        storedPresets.result = confirmedApply(1L)
        showModularReady()
        clickDisplayed("A")
        storedPresets.result = ModularPilotStoredPresetResult(
            ModularPilotWriteOutcome.Accepted(readySnapshot("A3954")),
            omittedFields = 0,
            presetRevision = 0L,
        )
        val before = modularState.value
        assertEquals(storedPresets.result, applyFromNotification("B", 2L))
        assertEquals(before, modularState.value)
        assertEquals("A", viewModel.modularStoredPresets.value.lastApplied)

        val delayed = CompletableDeferred<ModularPilotStoredPresetResult>()
        storedPresets.applyHandler = { _, _, _ -> delayed.await() }
        val response = async(start = CoroutineStart.UNDISPATCHED) { applyFromNotification("B", 2L) }
        applications.publish { before.copy(sequence = it, targetKey = before.targetKey + 1) }
        assertNull(modularState.value.lastAppliedPreset)
        delayed.complete(confirmedApply(2L))
        assertNull(response.await())
        assertNull(viewModel.modularStoredPresets.value.lastApplied)
        assertEquals(listOf(1L, 2L, 2L), storedPresets.appliedPresetRevisions)
    }

    @Test
    fun aNotificationApplicationReplacesTheScreenMarkAndSurvivesReentry() = runBlocking {
        val fields = listOf(QuickPresetField("wearingDetection", true.toValue(), true))
        storedPresets.presetsResult = StoredQuickPresetsState.Available(
            listOf(
                QuickPreset("Дорога", fields, 4L),
                QuickPreset("Работа", fields, 5L),
                QuickPreset("Дом", fields, 6L),
            ),
        )
        storedPresets.applyHandler = { _, _, revision -> confirmedApply(revision) }
        showModularReady()
        clickDisplayed("Дорога")
        assertEquals("Дорога", viewModel.modularStoredPresets.value.lastApplied)

        val shown = modularState.value
        val result = applyFromNotification("Работа", 5L)
        assertEquals(confirmedApply(5L), result)
        assertEquals("Работа", viewModel.modularStoredPresets.value.lastApplied)
        assertEquals(5L, viewModel.modularStoredPresets.value.lastAppliedRevision)
        assertTrue(modularState.value.sequence > shown.sequence)
        assertEquals(shown.view, modularState.value.view)

        store.clear()
        serviceRunning.value = true
        every { modularCoordinator.activeTargetAddress() } returns DISPLAYED_TARGET
        viewModel = newViewModel()
        store = ViewModelStore().apply { put("reopened", viewModel) }
        attachService()
        assertEquals("Работа", viewModel.modularStoredPresets.value.lastApplied)
        assertEquals(5L, viewModel.modularStoredPresets.value.lastAppliedRevision)
        val state = viewModel.modularStoredPresets.value
        val settings = mapOf("wearingDetection" to Setting.ToggleSetting(true))
        assertEquals(
            listOf("MatchesCurrent", "Applied", "MatchesCurrent"),
            state.presets.map { clientPresetSummary(it, settings, state.lastApplied).status },
        )
        assertEquals(listOf(4L, 5L), storedPresets.appliedPresetRevisions)
    }

    @Test
    fun appliedPresetMarkClearsOnANewGenerationOrSessionOfTheSameModel() {
        storedPresets.result = confirmedApply(4L)
        showModularWithPresets("В дороге", 4L)
        clickDisplayed("В дороге")
        assertEquals("В дороге", viewModel.modularStoredPresets.value.lastApplied)
        assertEquals(4L, viewModel.modularStoredPresets.value.lastAppliedRevision)

        // Same model and token, but a new connection generation: the old device's mark must clear.
        publishReady(token = 9, generation = 2)
        assertNull(viewModel.modularStoredPresets.value.lastApplied)
        assertNull(viewModel.modularStoredPresets.value.lastAppliedRevision)

        clickDisplayed("В дороге")
        assertEquals("В дороге", viewModel.modularStoredPresets.value.lastApplied)
        assertEquals(4L, viewModel.modularStoredPresets.value.lastAppliedRevision)
        // Same model with a new session token (another device of the same model) clears it too.
        publishReady(token = 10)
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
        viewModel.toggleModularStoredPresetField(displayedTarget("Поездка"), "ambientSoundMode", true)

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
        viewModel.toggleModularStoredPresetField(displayedTarget("Ночь"), "ambientSoundMode", true)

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
        viewModel.deleteModularStoredPreset(displayedTarget("Поездка"))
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
    fun lateDeleteAcknowledgementPreservesSlotsOfARecreatedPreset() = runBlocking {
        showModularWithPresets("Travel", 7L)
        val delayed = CompletableDeferred<ModularWriteResult>()
        storedPresets.writeHandler = { delayed.await() }
        viewModel.deleteModularStoredPreset(displayedTarget("Travel"))

        storedPresets.presetsResult = presetsOf("Travel" to 8L)
        storedPresets.identitiesResult = StoredQuickPresetIdentities.Available(
            listOf(StoredQuickPresetIdentity("Travel", 8L)),
        )
        delayed.complete(ModularWriteResult.Applied(fakeSnapshot()))

        assertEquals(8L, viewModel.modularStoredPresets.value.presets.single().revision)
        coVerify(exactly = 0) { quickPresetSlotDao.deleteByName(any(), any()) }
    }

    @Test
    fun aLocalSaveAndSlotAssignmentWaitForBothSpellingsOfTheOldNameToBeCleared() = runBlocking {
        showModularWithPresets("Travel", 7L)
        val finishingCleanup = CompletableDeferred<Unit>()
        coEvery { quickPresetSlotDao.deleteByName("A3954", "Travel") } coAnswers { finishingCleanup.await() }
        viewModel.deleteModularStoredPreset(displayedTarget("Travel"))
        viewModel.saveModularStoredPreset("Travel")
        viewModel.setModularQuickPresetSlot(0, "Travel")
        assertTrue(storedPresets.saved.isEmpty())
        coVerify(exactly = 0) { quickPresetSlotDao.upsert(any()) }

        finishingCleanup.complete(Unit)
        assertEquals(listOf("Travel"), storedPresets.saved)
        coVerify(exactly = 1) { quickPresetSlotDao.upsert(QuickPresetSlot("SoundcoreA3954", 0, "Travel")) }
    }

    @Test
    fun deletingStoredPresetClearsNotificationSlotsOfBothModelSpellings() = runBlocking {
        showModularWithPresets("В дороге", 1L)
        viewModel.deleteModularStoredPreset(displayedTarget("В дороге"))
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
        showModularWithPresets("В дороге", 1L)
        coEvery { quickPresetSlotDao.deleteByName(any(), any()) } throws IllegalStateException("disk")
        viewModel.deleteModularStoredPreset(displayedTarget("В дороге"))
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
        publishReady(token = 10, model = "A3062")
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
        publishReady(token = 10)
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
        publishReady(token = 10)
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
        applications.publish { closedPilotState(sequence = it) }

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
        publishReady(token = 10, model = "A3062")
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
        publishReady(token = 9, generation = 2)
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
        publishReady(token = 10)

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
        viewModel.deleteModularStoredPreset(displayedTarget("A"))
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
        viewModel.toggleModularStoredPresetField(displayedTarget("A"), "ambientSoundMode", true)
        viewModel.deleteModularStoredPreset(displayedTarget("A"))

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
    fun anEditCommittedDuringPhoneLinkLossRefreshesTheListWithoutClaimingSuccess() = runBlocking {
        showModularWithPresets("Travel", 7L)
        every { modularCoordinator.activeTargetAddress() } returns DISPLAYED_TARGET
        val delayed = CompletableDeferred<ModularWriteResult>()
        storedPresets.writeHandler = { delayed.await() }
        viewModel.toggleModularStoredPresetField(displayedTarget("Travel"), "ambientSoundMode", false)
        storedPresets.presetsResult = presetsOf("Travel" to 8L)
        blockPhoneLinkForDisplayedTarget()
        delayed.complete(ModularWriteResult.Applied(fakeSnapshot()))

        val after = viewModel.modularStoredPresets.value
        assertEquals(8L, after.presets.single().revision)
        assertEquals(
            ModularPilotWriteOutcome.Failed(ModularPilotCommandFailure.Unconfirmed),
            (after.feedback as ModularStoredPresetFeedback.Result).result.outcome,
        )
        verify(exactly = 1) { modularPilotSurfacePresenter.refresh() }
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
            viewModel.deleteModularStoredPreset(displayedTarget(name))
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
            publishReady(token = 10, revision = 2)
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
        publishReady(token = 9, revision = 3)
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
        applications.publish {
            stateOf(
                sequence = it,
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
        }
        assertTrue(viewModel.modularScreenState.value?.pilotState?.view?.connection is ModularPilotConnection.Failed)
    }
}
