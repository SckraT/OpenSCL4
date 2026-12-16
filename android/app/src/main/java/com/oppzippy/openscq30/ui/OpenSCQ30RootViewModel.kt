package com.oppzippy.openscq30.ui

import android.app.Application
import android.util.Log
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.oppzippy.openscq30.android.IntentFactory
import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import com.oppzippy.openscq30.features.equalizer.storage.LegacyEqualizerProfileDao
import com.oppzippy.openscq30.features.modular.ModularDeviceService
import com.oppzippy.openscq30.features.modular.ModularPilotConnection
import com.oppzippy.openscq30.features.modular.ModularPilotPeer
import com.oppzippy.openscq30.features.modular.ModularPilotPeerAction
import com.oppzippy.openscq30.features.modular.ModularPilotState
import com.oppzippy.openscq30.features.modular.ModularSettingsWriter
import com.oppzippy.openscq30.features.modular.toBinding
import com.oppzippy.openscq30.features.modular.toPilotWriteOutcome
import com.oppzippy.openscq30.features.preferences.Preferences
import com.oppzippy.openscq30.features.soundcoredevice.service.ConnectionStatus
import com.oppzippy.openscq30.features.soundcoredevice.service.DeviceService
import com.oppzippy.openscq30.features.soundcoredevice.service.isSameSession
import com.oppzippy.openscq30.features.statusnotification.storage.FeaturedSettingSlotDao
import com.oppzippy.openscq30.features.statusnotification.storage.QuickPresetSlotDao
import com.oppzippy.openscq30.features.whatsnew.Version2BreakingChangesMessage
import com.oppzippy.openscq30.lib.bindings.OpenScq30Session
import com.oppzippy.openscq30.lib.wrapper.Value
import com.oppzippy.openscq30.ui.utils.ToastHandler
import dagger.hilt.android.lifecycle.HiltViewModel
import javax.inject.Inject
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.job
import kotlinx.coroutines.launch

/** The modular session owned by the bound service, together with the saved target used for navigation only. */
data class ModularDeviceScreenState(val address: String?, val pilotState: ModularPilotState)

@HiltViewModel
class OpenSCQ30RootViewModel @Inject constructor(
    private val session: OpenScq30Session,
    private val application: Application,
    private val intentFactory: IntentFactory,
    private val quickPresetSlotDao: QuickPresetSlotDao,
    private val featuredSettingSlotDao: FeaturedSettingSlotDao,
    private val legacyEqualizerProfileDao: LegacyEqualizerProfileDao,
    private val preferences: Preferences,
    private val modularDeviceService: ModularDeviceService,
    private val modularCoordinator: AutoConnectCoordinator,
    val version2BreakingChangesMessage: Version2BreakingChangesMessage,
    val toastHandler: ToastHandler = ToastHandler(),
) : AndroidViewModel(application) {
    private var isDeviceServiceBound = false
    private var lastSelectedMacAddress: String? = null
    private var pendingMacAddress: String? = null
    private val deviceServiceConnection = DeviceServiceConnection { unbindDeviceService() }
    private val visibleConnectionStatusFlow = MutableStateFlow<ConnectionStatus>(ConnectionStatus.Disconnected)
    val connectionStatusFlow = visibleConnectionStatusFlow.asStateFlow()

    var deviceSettingsManager = MutableStateFlow<DeviceSettingsManager?>(null)
        private set

    private val modularSelectionState = MutableStateFlow<ModularSelection?>(null)
    private val modularTargetPresentationState = MutableStateFlow<TargetPresentation?>(null)
    private var sawModularTarget = false
    private var lastObservedModularState: ModularPilotState? = null

    private val modularWriter = ModularSettingsWriter(
        scope = viewModelScope,
        sessionState = modularCoordinator.pilotState,
        write = { settingId, value, revision, sessionToken ->
            modularDeviceService.writeSetting(settingId, value, revision, sessionToken).toPilotWriteOutcome()
        },
    )
    val modularPendingWrites: StateFlow<Map<String, PendingSettingWrite>> = modularWriter.pendingWrites
    val modularWriteFeedback = modularWriter.feedback

    /**
     * The closed-mode session of the bound service for the selected saved target.
     *
     * The screen only sees a state whose target is the service's current target and whose campaign
     * [ModularPilotState.targetKey] and sequence are newer than the values captured for that target. The
     * target key is published atomically with the state, so a revision of the old session that arrives
     * after the service handover already shows the new address — but before the coordinator starts the new
     * campaign — keeps the old key and is rejected. A session re-attached after an Activity or process
     * recreation is adopted without opening another one.
     */
    val modularScreenState: StateFlow<ModularDeviceScreenState?> = combine(
        deviceServiceConnection.modularPilotStateFlow,
        modularTargetPresentationState,
        modularSelectionState,
    ) { state, target, selection ->
        if (state == null || state.view.connection is ModularPilotConnection.Closed) {
            return@combine null
        }
        val address: String
        val minimumSequenceExclusive: Long
        val minimumTargetKeyExclusive: Long
        if (selection != null) {
            if (target == null || !target.address.equals(selection.address, ignoreCase = true)) {
                return@combine null
            }
            address = selection.address
            minimumSequenceExclusive = selection.startSequence
            minimumTargetKeyExclusive = selection.startTargetKey
        } else {
            val shown = target ?: return@combine null
            address = shown.address
            minimumSequenceExclusive = shown.minimumSequenceExclusive
            minimumTargetKeyExclusive = shown.minimumTargetKeyExclusive
        }
        if (state.targetKey <= minimumTargetKeyExclusive || state.sequence <= minimumSequenceExclusive) {
            return@combine null
        }
        ModularDeviceScreenState(address, state)
    }.stateIn(viewModelScope, SharingStarted.Eagerly, null)

    private data class ModularSelection(val address: String, val startSequence: Long, val startTargetKey: Long)

    private data class TargetPresentation(
        val address: String,
        val minimumSequenceExclusive: Long,
        val minimumTargetKeyExclusive: Long,
    )

    companion object {
        const val TAG = "OpenSCQ30RootViewModel"
    }

    init {
        viewModelScope.launch {
            DeviceService.isRunning.collectLatest { isRunning ->
                if (isRunning) {
                    bindDeviceService()
                } else {
                    unbindDeviceService()
                }
            }
        }

        viewModelScope.launch {
            deviceServiceConnection.connectionStatusFlow.collect {
                if (modularSelectionState.value != null) {
                    // The closed-mode handover releases a previous legacy connection, which reports
                    // Disconnected while the modular session is about to open. That release must not unbind
                    // the service or clear the new modular selection.
                    updateVisibleConnectionStatus()
                    return@collect
                }
                when (it) {
                    is ConnectionStatus.Connecting -> {
                        rememberConnectionAddress(it.macAddress)
                    }

                    is ConnectionStatus.Connected -> {
                        rememberConnectionAddress(it.macAddress)
                    }

                    is ConnectionStatus.Recovering -> {
                        rememberConnectionAddress(it.macAddress)
                    }

                    is ConnectionStatus.Lost -> {
                        rememberConnectionAddress(it.macAddress)
                    }

                    ConnectionStatus.Disconnected -> {
                        pendingMacAddress = null
                        unbindDeviceService()
                    }

                    ConnectionStatus.AwaitingConnection -> Unit
                }
                updateVisibleConnectionStatus()
                keepOrReplaceSettingsManager(it)
            }
        }

        viewModelScope.launch {
            deviceServiceConnection.modularTargetAddressFlow.collect { address ->
                if (address == null) {
                    modularTargetPresentationState.value = null
                    return@collect
                }
                val previous = lastObservedModularState ?: modularCoordinator.pilotState.value
                val minimumSequenceExclusive = if (!sawModularTarget) {
                    -1L
                } else {
                    previous.sequence
                }
                val minimumTargetKeyExclusive = if (!sawModularTarget) -1L else previous.targetKey
                sawModularTarget = true
                modularTargetPresentationState.value = TargetPresentation(
                    address,
                    minimumSequenceExclusive,
                    minimumTargetKeyExclusive,
                )
            }
        }

        viewModelScope.launch {
            modularCoordinator.pilotState.collect { lastObservedModularState = it }
        }
    }

    /**
     * Recovering and lost keep the device object, so the settings and the current screen must survive. Only
     * an explicit close or a different device replaces or clears the settings manager.
     */
    private fun keepOrReplaceSettingsManager(status: ConnectionStatus) {
        val manager = status.deviceManager
        if (manager == null) {
            deviceSettingsManager.value?.close()
            deviceSettingsManager.value = null
        } else if (deviceSettingsManager.value?.deviceManager !== manager) {
            deviceSettingsManager.value?.close()
            deviceSettingsManager.value = DeviceSettingsManager(
                session = session,
                deviceManager = manager,
                parent = viewModelScope.coroutineContext.job,
                quickPresetSlotDao = quickPresetSlotDao,
                featuredSettingSlotDao = featuredSettingSlotDao,
                legacyEqualizerProfileDao = legacyEqualizerProfileDao,
                toastHandler = toastHandler,
            )
        }
    }

    private fun rememberConnectionAddress(macAddress: String?) {
        // An existing binding can report its old connection before the next start intent is handled.
        if (pendingMacAddress == null || macAddress == null ||
            pendingMacAddress.equals(macAddress, ignoreCase = true)
        ) {
            lastSelectedMacAddress = macAddress ?: lastSelectedMacAddress
            pendingMacAddress = null
        }
    }

    private fun updateVisibleConnectionStatus() {
        visibleConnectionStatusFlow.value = pendingMacAddress?.let { ConnectionStatus.Connecting(it) }
            ?: deviceServiceConnection.connectionStatusFlow.value
    }

    fun selectDevice(macAddress: String) {
        if (preferences.modularSession) {
            selectModularDevice(macAddress)
            return
        }
        modularSelectionState.value = null
        modularTargetPresentationState.value = null
        modularWriter.resetForNewSelection()
        val current = connectionStatusFlow.value
        // A lost session may be retried; a recovering one already has a retry in flight.
        if ((pendingMacAddress == null && current.isSameSession(macAddress)) ||
            pendingMacAddress.equals(macAddress, ignoreCase = true)
        ) {
            return
        }
        lastSelectedMacAddress = macAddress
        pendingMacAddress = macAddress
        updateVisibleConnectionStatus()
        val intent = intentFactory(application, DeviceService::class.java)
        intent.putExtra(DeviceService.INTENT_EXTRA_MAC_ADDRESS, macAddress)
        try {
            application.startForegroundService(intent)
        } catch (ex: SecurityException) {
            handleServiceStartFailure(ex)
            return
        } catch (ex: IllegalStateException) {
            handleServiceStartFailure(ex)
            return
        }
        bindDeviceService()
    }

    private fun selectModularDevice(macAddress: String) {
        val current = modularCoordinator.pilotState.value
        val targetAddress = deviceServiceConnection.modularTargetAddressFlow.value
        val sameTarget = targetAddress?.equals(macAddress, ignoreCase = true) == true

        if (sameTarget && current.view.connection !is ModularPilotConnection.Closed) {
            closeLegacySettings()
            if (current.view.connection !is ModularPilotConnection.Failed) {
                // The service already owns this target (screen re-entry, Activity recreation): adopt the
                // confirmed session instead of asking the coordinator to open a second one.
                modularSelectionState.value = ModularSelection(macAddress, current.sequence - 1, current.targetKey - 1)
                lastSelectedMacAddress = macAddress
                pendingMacAddress = macAddress
                updateVisibleConnectionStatus()
                bindDeviceService()
                return
            }
            modularSelectionState.value = ModularSelection(macAddress, current.sequence, current.targetKey)
            modularWriter.resetForNewSelection()
            lastSelectedMacAddress = macAddress
            pendingMacAddress = macAddress
            updateVisibleConnectionStatus()
            bindDeviceService()
            // A lost or terminal session retries the campaign the coordinator already resolved for this target.
            modularCoordinator.requestSessionOpen(expectedRevision = current.sequence)
            return
        }

        modularSelectionState.value = ModularSelection(macAddress, current.sequence, current.targetKey)
        modularWriter.resetForNewSelection()
        closeLegacySettings()
        lastSelectedMacAddress = macAddress
        pendingMacAddress = macAddress
        updateVisibleConnectionStatus()
        val intent = intentFactory(application, DeviceService::class.java)
        intent.putExtra(DeviceService.INTENT_EXTRA_MAC_ADDRESS, macAddress)
        try {
            application.startForegroundService(intent)
        } catch (ex: SecurityException) {
            handleServiceStartFailure(ex)
            return
        } catch (ex: IllegalStateException) {
            handleServiceStartFailure(ex)
            return
        }
        bindDeviceService()
    }

    private fun closeLegacySettings() {
        deviceSettingsManager.value?.close()
        deviceSettingsManager.value = null
    }

    fun setModularSettingValues(settingValues: List<Pair<String, Value>>) {
        val screen = modularScreenState.value ?: return
        modularWriter.submit(screen.pilotState, settingValues)
    }

    fun setModularPeerAction(displayed: ModularPilotState, peer: ModularPilotPeer, action: ModularPilotPeerAction) {
        modularWriter.submitPeerAction(
            displayed,
            peer.id,
            action,
        ) { peerId, peerAction, revision, sessionToken ->
            modularDeviceService.writePeer(
                peerId = peerId,
                action = peerAction.toBinding(),
                expectedRevision = revision,
                expectedSession = sessionToken,
            ).toPilotWriteOutcome()
        }
    }

    fun onDeviceUnpaired(macAddress: String) {
        val activeAddress = connectionStatusFlow.value.macAddress
        val activeModularAddress = modularScreenState.value?.address
            ?: deviceServiceConnection.modularTargetAddressFlow.value
        if (activeAddress.equals(macAddress, ignoreCase = true) ||
            modularSelectionState.value?.address.equals(macAddress, ignoreCase = true) ||
            activeModularAddress.equals(macAddress, ignoreCase = true)
        ) {
            stopDeviceService()
        }
        if (lastSelectedMacAddress.equals(macAddress, ignoreCase = true)) lastSelectedMacAddress = null
    }

    fun retryConnection() {
        val modular = modularScreenState.value
        if (modular != null) {
            modularCoordinator.requestSessionOpen(expectedRevision = modular.pilotState.sequence)
            return
        }
        lastSelectedMacAddress?.let { macAddress ->
            if (preferences.modularSession) selectModularDevice(macAddress) else selectDevice(macAddress)
        }
    }

    private fun handleServiceStartFailure(ex: Exception) {
        pendingMacAddress = null
        modularSelectionState.value = null
        modularWriter.resetForNewSelection()
        updateVisibleConnectionStatus()
        Log.e(TAG, "failed to start service", ex)
    }

    private fun bindDeviceService() {
        if (isDeviceServiceBound) return
        try {
            isDeviceServiceBound = application.bindService(
                intentFactory(application, DeviceService::class.java),
                deviceServiceConnection,
                0,
            )
            if (!isDeviceServiceBound) pendingMacAddress = null
            updateVisibleConnectionStatus()
        } catch (ex: SecurityException) {
            pendingMacAddress = null
            updateVisibleConnectionStatus()
            Log.e(TAG, "failed to bind service", ex)
        }
    }

    private fun unbindDeviceService() {
        pendingMacAddress = null
        modularSelectionState.value = null
        modularTargetPresentationState.value = null
        modularWriter.resetForNewSelection()
        if (isDeviceServiceBound) {
            isDeviceServiceBound = false
            application.unbindService(deviceServiceConnection)
        }
        deviceServiceConnection.close()
        updateVisibleConnectionStatus()
    }

    override fun onCleared() {
        unbindDeviceService()
        deviceSettingsManager.value?.close()
        deviceSettingsManager.value = null
        super.onCleared()
    }

    fun stopDeviceService() {
        pendingMacAddress = null
        modularSelectionState.value = null
        modularTargetPresentationState.value = null
        modularWriter.resetForNewSelection()
        // stopService alone leaves the native connection open if a widget screen is also bound.
        val disconnectIntent = intentFactory(DeviceService.ACTION_DISCONNECT)
        disconnectIntent.setPackage(application.packageName)
        application.sendBroadcast(disconnectIntent)
        unbindDeviceService()
        application.stopService(intentFactory(application, DeviceService::class.java))
    }
}
