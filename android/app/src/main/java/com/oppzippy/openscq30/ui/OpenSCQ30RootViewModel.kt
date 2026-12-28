package com.oppzippy.openscq30.ui

import android.app.Application
import android.util.Log
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.oppzippy.openscq30.android.IntentFactory
import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import com.oppzippy.openscq30.features.equalizer.storage.LegacyEqualizerProfile
import com.oppzippy.openscq30.features.equalizer.storage.LegacyEqualizerProfileDao
import com.oppzippy.openscq30.features.modular.ModularDeviceService
import com.oppzippy.openscq30.features.modular.ModularPilotConnection
import com.oppzippy.openscq30.features.modular.ModularPilotOperationError
import com.oppzippy.openscq30.features.modular.ModularPilotPeer
import com.oppzippy.openscq30.features.modular.ModularPilotPeerAction
import com.oppzippy.openscq30.features.modular.ModularPilotRejection
import com.oppzippy.openscq30.features.modular.ModularPilotState
import com.oppzippy.openscq30.features.modular.ModularPilotStoredPresetResult
import com.oppzippy.openscq30.features.modular.ModularPilotSurfacePresenter
import com.oppzippy.openscq30.features.modular.ModularPilotWriteOutcome
import com.oppzippy.openscq30.features.modular.ModularSessionNotOpenException
import com.oppzippy.openscq30.features.modular.ModularSessionReplacedException
import com.oppzippy.openscq30.features.modular.ModularSessionToken
import com.oppzippy.openscq30.features.modular.ModularSettingsWriter
import com.oppzippy.openscq30.features.modular.StoredQuickPresetFailure
import com.oppzippy.openscq30.features.modular.StoredQuickPresetLibrary
import com.oppzippy.openscq30.features.modular.StoredQuickPresetsState
import com.oppzippy.openscq30.features.modular.confirmedSnapshot
import com.oppzippy.openscq30.features.modular.legacyDeviceModelKey
import com.oppzippy.openscq30.features.modular.toBinding
import com.oppzippy.openscq30.features.modular.toPilotLiveEqualizerOutcome
import com.oppzippy.openscq30.features.modular.toPilotOperationError
import com.oppzippy.openscq30.features.modular.toPilotWriteOutcome
import com.oppzippy.openscq30.features.modular.unconfirmedOnPhoneLinkBlock
import com.oppzippy.openscq30.features.phonelink.PhoneLinkConfirmedIdentity
import com.oppzippy.openscq30.features.phonelink.PhoneLinkControlGate
import com.oppzippy.openscq30.features.phonelink.PhoneLinkMonitor
import com.oppzippy.openscq30.features.phonelink.PhoneLinkSignals
import com.oppzippy.openscq30.features.preferences.Preferences
import com.oppzippy.openscq30.features.soundcoredevice.service.ConnectionStatus
import com.oppzippy.openscq30.features.soundcoredevice.service.DeviceService
import com.oppzippy.openscq30.features.soundcoredevice.service.isSameSession
import com.oppzippy.openscq30.features.statusnotification.storage.FeaturedSettingSlot
import com.oppzippy.openscq30.features.statusnotification.storage.FeaturedSettingSlotDao
import com.oppzippy.openscq30.features.statusnotification.storage.QuickPresetSlot
import com.oppzippy.openscq30.features.statusnotification.storage.QuickPresetSlotDao
import com.oppzippy.openscq30.features.whatsnew.Version2BreakingChangesMessage
import com.oppzippy.openscq30.lib.bindings.ModularServiceException
import com.oppzippy.openscq30.lib.bindings.ModularWriteResult
import com.oppzippy.openscq30.lib.bindings.OpenScq30Session
import com.oppzippy.openscq30.lib.wrapper.QuickPreset
import com.oppzippy.openscq30.lib.wrapper.Value
import com.oppzippy.openscq30.ui.utils.ToastHandler
import dagger.Lazy as DaggerLazy
import dagger.hilt.android.lifecycle.HiltViewModel
import javax.inject.Inject
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.job
import kotlinx.coroutines.launch

/**
 * A modular session shown by the UI, together with its address: the session owned by the bound service
 * with the saved target used for navigation only, or the live session the application coordinator owns
 * on a cold start.
 */
data class ModularDeviceScreenState(val address: String?, val pilotState: ModularPilotState)

/** Which stored quick-preset action produced [ModularStoredPresetFeedback]. */
enum class ModularStoredPresetAction { APPLY, SAVE, TOGGLE, DELETE }

/** The typed result of one stored quick-preset action. */
sealed interface ModularStoredPresetFeedback {
    val name: String
    val action: ModularStoredPresetAction

    data class Result(
        override val name: String,
        override val action: ModularStoredPresetAction,
        val result: ModularPilotStoredPresetResult,
    ) : ModularStoredPresetFeedback

    data class Failure(
        override val name: String,
        override val action: ModularStoredPresetAction,
        val failure: ModularPilotOperationError,
    ) : ModularStoredPresetFeedback
}

/** The standard screen's view of the migrated quick presets of the connected model. */
data class ModularStoredPresetsUiState(
    val model: String? = null,
    val sessionToken: ModularSessionToken? = null,
    val generation: Long? = null,
    val presets: List<QuickPreset> = emptyList(),
    val failure: StoredQuickPresetFailure? = null,
    val lastApplied: String? = null,
    /** The stored revision of [lastApplied]; null when no preset is marked. */
    val lastAppliedRevision: Long? = null,
    val feedback: ModularStoredPresetFeedback? = null,
    /** Distinguishes successive equal results in StateFlow and in the card's dismiss callback. */
    val feedbackAttempt: Long? = null,
)

/**
 * Re-checks the applied mark against the list that was just loaded.
 *
 * The mark survives only while the same preset name is still stored with the same record revision;
 * an edited, deleted or recreated record clears it. The screen and its Compose check share this
 * one rule, so the check cannot pass on a clearing the production code does not perform.
 */
internal fun ModularStoredPresetsUiState.reconciledAppliedMark(
    presets: List<QuickPreset>,
): ModularStoredPresetsUiState {
    val name = lastApplied
    if (name == null) {
        return if (lastAppliedRevision == null) this else copy(lastAppliedRevision = null)
    }
    val stored = presets.firstOrNull { it.name == name }
    return if (stored != null && stored.revision == lastAppliedRevision) {
        this
    } else {
        copy(lastApplied = null, lastAppliedRevision = null)
    }
}

/**
 * The stored record one displayed apply action was built for.
 *
 * The identity is fixed when the card is composed: the model, the record name and its stored revision,
 * and the session the list was loaded for. A callback of an older card keeps this identity, so the
 * session refuses it instead of applying the record the store holds now.
 */
data class ModularStoredPresetActionTarget(
    val model: String,
    val name: String,
    val revision: Long,
    val sessionToken: ModularSessionToken?,
    val generation: Long?,
)

/** The identity of one displayed card, or null while the list has no model to apply through. */
fun ModularStoredPresetsUiState.storedPresetTarget(preset: QuickPreset): ModularStoredPresetActionTarget? = model?.let {
    ModularStoredPresetActionTarget(it, preset.name, preset.revision, sessionToken, generation)
}

/** The record one composition displayed under a name, or null while that composition does not show it. */
internal fun List<QuickPreset>.displayedStoredPreset(name: String): QuickPreset? = firstOrNull { it.name == name }

/**
 * The name-resolving apply callback of one composition.
 *
 * The callback resolves a name in the list that composition displayed, so a callback an older
 * composition captured keeps the record version that composition showed instead of reading the list as
 * it is when the click arrives. The device settings screen and the Compose boundary test build the
 * callback with this one function.
 */
internal fun List<QuickPreset>.displayedStoredPresetAction(apply: (QuickPreset) -> Unit): (String) -> Unit =
    { name -> displayedStoredPreset(name)?.let(apply) }

/**
 * The apply action of one composition.
 *
 * The action carries the identity of the record that composition displayed, so a callback of an older
 * card keeps that identity instead of reading the state as it is when the click arrives. The root
 * screen and the Compose boundary test build the action with this one function.
 */
internal fun ModularStoredPresetsUiState.storedPresetApplyAction(
    apply: (ModularStoredPresetActionTarget) -> Unit,
): (QuickPreset) -> Unit = { preset -> storedPresetTarget(preset)?.let(apply) }

/**
 * Whether the screen still shows the session and the record one apply action was composed for.
 *
 * The view model and the Compose boundary share this one rule, so a callback of an older card cannot be
 * admitted by a check the production code does not perform itself.
 */
internal fun ModularStoredPresetsUiState.admitsStoredPresetTarget(target: ModularStoredPresetActionTarget): Boolean {
    if (model != target.model || sessionToken != target.sessionToken || generation != target.generation) {
        return false
    }
    return presets.any { it.name == target.name && it.revision == target.revision }
}

@HiltViewModel
class OpenSCQ30RootViewModel @Inject constructor(
    private val session: DaggerLazy<OpenScq30Session>,
    private val application: Application,
    private val intentFactory: IntentFactory,
    private val quickPresetSlotDao: QuickPresetSlotDao,
    private val featuredSettingSlotDao: FeaturedSettingSlotDao,
    private val legacyEqualizerProfileDao: LegacyEqualizerProfileDao,
    private val preferences: Preferences,
    private val phoneLinkMonitor: PhoneLinkMonitor,
    private val modularDeviceService: ModularDeviceService,
    private val modularCoordinator: AutoConnectCoordinator,
    private val modularPilotSurfacePresenter: ModularPilotSurfacePresenter,
    private val storedPresets: StoredQuickPresetLibrary,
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
        writeLiveEqualizer = { value, revision, sessionToken ->
            modularDeviceService.setEqualizerLive(value, revision, sessionToken).toPilotLiveEqualizerOutcome()
        },
        isPhoneLinkBlocked = { modularPhoneLinkBlocked() },
    )
    val modularPendingWrites: StateFlow<Map<String, PendingSettingWrite>> = modularWriter.pendingWrites
    val modularWriteFeedback = modularWriter.feedback
    val phoneLinkSignals = phoneLinkMonitor.snapshot
    private val _phoneLinkBlockedState = MutableStateFlow(false)
    val phoneLinkBlockedState: StateFlow<Boolean> = _phoneLinkBlockedState.asStateFlow()
    private val _phoneLinkSyncingState = MutableStateFlow(false)
    val phoneLinkSyncingState: StateFlow<Boolean> = _phoneLinkSyncingState.asStateFlow()
    private val phoneLinkGate = PhoneLinkControlGate()

    private val _modularStoredPresets = MutableStateFlow(ModularStoredPresetsUiState())
    val modularStoredPresets: StateFlow<ModularStoredPresetsUiState> = _modularStoredPresets.asStateFlow()

    /**
     * Monotonic identity of the latest stored-preset apply attempt.
     *
     * A result carries the attempt it belongs to, so a late result of an older attempt can never
     * overwrite the feedback or the applied mark of a newer attempt.
     */
    private var presetApplyAttempt = 0L

    // All preset actions share one feedback area. A newer store action supersedes
    // feedback, but only a newer apply can supersede an in-flight device confirmation.
    private var presetFeedbackAttempt = 0L

    /**
     * Every apply attempt that has not reported yet.
     *
     * An older attempt can still be admitted after a newer one when the newer one changed no
     * device revision, so the device may end up holding the older attempt's values. A mark is
     * therefore not set while an older attempt is still in flight, and a confirmed result of an
     * older attempt clears the mark when it reports, so no mark names a record the device may not
     * hold. The screen calls this on the main thread, which is also the dispatcher of the view-model
     * scope, so the set needs no further synchronisation.
     */
    private val pendingPresetApplyAttempts = mutableSetOf<Long>()

    /**
     * The newest reload of the stored preset list.
     *
     * A reload reads the library off the main thread, so two reloads can finish out of order. Only
     * the newest one may publish: an older list would keep a mark the store no longer confirms and
     * would offer a record version the bridge already refuses.
     */
    private var presetReloadGeneration = 0L
    val modularLegacyEqualizerProfiles: StateFlow<List<LegacyEqualizerProfile>> =
        legacyEqualizerProfileDao.all().stateIn(viewModelScope, SharingStarted.Eagerly, emptyList())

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

    /**
     * A live modular session the application coordinator still owns while this view model has no bound
     * target yet, such as on a cold start of the Activity. Derived from the application-scoped coordinator
     * rather than the service binding; the virtual demo and a closed session are excluded.
     */
    val modularLiveSessionState: StateFlow<ModularDeviceScreenState?> = modularCoordinator.pilotState
        .map { state -> liveModularSession(state, modularCoordinator.activeTargetAddress()) }
        .stateIn(
            viewModelScope,
            SharingStarted.Eagerly,
            // The coordinator already owns the session when this view model is created on a cold start, so the
            // first composition of the list must not wait for the first emission.
            liveModularSession(modularCoordinator.pilotState.value, modularCoordinator.activeTargetAddress()),
        )

    private fun liveModularSession(state: ModularPilotState, activeTargetAddress: String?): ModularDeviceScreenState? {
        if (activeTargetAddress.isNullOrBlank() || state.view.connection is ModularPilotConnection.Closed) {
            return null
        }
        return ModularDeviceScreenState(activeTargetAddress, state)
    }

    /**
     * The modular session the device list shows: the bound screen state when this view model has one for the
     * device the coordinator actually owns, otherwise the live session the application coordinator still owns.
     * A bound state for another device is stale and must not hide the live session or show control over a
     * disconnected device.
     */
    val modularListSessionState: StateFlow<ModularDeviceScreenState?> = combine(
        modularScreenState,
        modularLiveSessionState,
    ) { bound, live -> selectListSession(bound, live) }
        .stateIn(
            viewModelScope,
            SharingStarted.Eagerly,
            selectListSession(modularScreenState.value, modularLiveSessionState.value),
        )

    /**
     * Prefers the bound screen state only while it describes the same device as the live coordinator session;
     * a stale bound state of another device never masks the current target or resurrects a disconnected one.
     */
    private fun selectListSession(
        bound: ModularDeviceScreenState?,
        live: ModularDeviceScreenState?,
    ): ModularDeviceScreenState? = when {
        bound == null -> live
        live == null -> bound
        sameModularTarget(bound.address, live.address) -> bound
        else -> live
    }

    private fun sameModularTarget(left: String?, right: String?): Boolean =
        left != null && right != null && left.equals(right, ignoreCase = true)

    private fun modularSlotModel(): String? =
        modularScreenState.value?.pilotState?.view?.connection?.confirmedSnapshot()?.model
            ?.let(::legacyDeviceModelKey)

    /** Featured-setting slots of the displayed closed-mode model, in the same Room rows the notification uses. */
    val modularFeaturedSettingSlots: StateFlow<List<String?>> = modularScreenState
        .map { it?.pilotState?.view?.connection?.confirmedSnapshot()?.model?.let(::legacyDeviceModelKey) }
        .distinctUntilChanged()
        .flatMapLatest { model ->
            if (model == null) flowOf(emptyList()) else featuredSettingSlotDao.allSettingIds(model)
        }
        .map { slots -> List(2) { slots.getOrNull(it) } }
        .stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), listOf(null, null))

    /** Quick-preset slots of the displayed closed-mode model, in the same Room rows the notification uses. */
    val modularQuickPresetSlots: StateFlow<List<String?>> = modularScreenState
        .map { it?.pilotState?.view?.connection?.confirmedSnapshot()?.model?.let(::legacyDeviceModelKey) }
        .distinctUntilChanged()
        .flatMapLatest { model ->
            if (model == null) flowOf(emptyList()) else quickPresetSlotDao.allNames(model)
        }
        .map { slots -> List(2) { slots.getOrNull(it) } }
        .stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), listOf(null, null))

    fun setModularFeaturedSettingSlot(index: Int, settingId: String?) {
        val model = modularSlotModel() ?: return
        viewModelScope.launch {
            if (settingId == null) {
                featuredSettingSlotDao.delete(model, index)
            } else {
                featuredSettingSlotDao.upsert(FeaturedSettingSlot(model, index, settingId))
            }
            modularPilotSurfacePresenter.refresh()
        }
    }

    fun setModularQuickPresetSlot(index: Int, name: String?) {
        val model = modularSlotModel() ?: return
        viewModelScope.launch {
            if (name == null) {
                quickPresetSlotDao.delete(model, index)
            } else {
                quickPresetSlotDao.upsert(QuickPresetSlot(model, index, name))
            }
            modularPilotSurfacePresenter.refresh()
        }
    }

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
            modularCoordinator.pilotState.collect { state ->
                lastObservedModularState = state
                // A Closed revision is not by itself a service stop: switching the preference off while a
                // session is active releases the modular session on the same running service, which then
                // connects legacy (#424). A real stop is observed through DeviceService.isRunning below.
                // A settled coordinator failure or close must not leave the synthetic pending Connecting
                // of an unbound closed-mode selection on the card forever.
                val connection = state.view.connection
                if (modularSelectionState.value != null &&
                    (connection is ModularPilotConnection.Failed || connection is ModularPilotConnection.Closed)
                ) {
                    pendingMacAddress = null
                    updateVisibleConnectionStatus()
                }
            }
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
                session = session.get(),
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
        if (modularPhoneLinkBlocked()) return
        modularWriter.submit(screen.pilotState, settingValues)
    }

    /** Publishes one live equalizer curve for the snapshot the bands were displayed from. */
    fun setModularLiveEqualizer(values: List<Short>) {
        val screen = modularScreenState.value ?: return
        if (modularPhoneLinkBlocked()) return
        modularWriter.submitLiveEqualizer(screen.pilotState, values)
    }

    private fun modularPhoneLinkBlocked(): Boolean {
        updatePhoneLinkBlocked(phoneLinkMonitor.snapshot.value)
        return _phoneLinkBlockedState.value
    }

    /**
     * A lost phone link invalidates the currently displayed Ready session too.
     * After the link returns, only a Ready snapshot of another confirmed identity (another
     * session or another confirmed revision) clears the block.
     *
     * The gate reads the same shared pilot state and uses the same confirmed snapshot identity as
     * the service, pilot view model and surface presenter, so every owner derives its block from one
     * fact rather than from an owner-specific marker.
     */
    @Synchronized
    private fun updatePhoneLinkBlocked(signals: PhoneLinkSignals) {
        val pilot = modularCoordinator.pilotState.value
        val ready = pilot.view.connection is ModularPilotConnection.Ready
        val freshness = phoneLinkGate.update(
            signals = signals,
            address = modularCoordinator.activeTargetAddress(),
            liveSession = ready,
            identity = PhoneLinkConfirmedIdentity(pilot.sessionToken, pilot.view.revision),
            ready = ready,
        )
        _phoneLinkBlockedState.value = freshness.blocked
        _phoneLinkSyncingState.value = freshness.needsFreshSync
    }

    init {
        phoneLinkMonitor.start()
        viewModelScope.launch {
            combine(
                phoneLinkMonitor.snapshot,
                modularListSessionState,
                deviceServiceConnection.modularTargetAddressFlow,
            ) { signals, _, _ -> signals }
                .collect { signals ->
                    updatePhoneLinkBlocked(signals)
                }
        }
        viewModelScope.launch {
            modularScreenState.collect { screen ->
                val connection = screen?.pilotState?.view?.connection
                val model = connection?.confirmedSnapshot()?.model
                val token = screen?.pilotState?.sessionToken
                val generation = screen?.pilotState?.view?.generation
                val current = _modularStoredPresets.value
                val replaced = model != current.model || token != current.sessionToken ||
                    generation != current.generation
                // Keep observing the link while a library read suspends. A failed link
                // can retain its last confirmed snapshot, token and generation.
                // Retire its attempts even if no record had been marked yet.
                if (replaced || connection !is ModularPilotConnection.Ready) {
                    pendingPresetApplyAttempts.clear()
                }
                if (model != current.model) {
                    _modularStoredPresets.value = ModularStoredPresetsUiState(
                        model = model,
                        sessionToken = token,
                        generation = generation,
                    )
                    if (model != null) launch { reloadStoredPresets(model) }
                } else if (replaced) {
                    _modularStoredPresets.update {
                        it.copy(
                            sessionToken = token,
                            generation = generation,
                            lastApplied = null,
                            lastAppliedRevision = null,
                            feedback = null,
                            feedbackAttempt = null,
                        )
                    }
                    // The new connection reads its own list: a read of the previous connection must not
                    // publish the list it read into this state.
                    if (model != null) launch { reloadStoredPresets(model) }
                } else if (connection !is ModularPilotConnection.Ready &&
                    (current.lastApplied != null || current.lastAppliedRevision != null)
                ) {
                    _modularStoredPresets.update {
                        it.copy(lastApplied = null, lastAppliedRevision = null)
                    }
                }
            }
        }
        viewModelScope.launch {
            storedPresets.storeUpdates.collect {
                _modularStoredPresets.value.model?.let { model -> reloadStoredPresets(model) }
            }
        }
    }

    private suspend fun reloadStoredPresets(model: String) {
        val reload = ++presetReloadGeneration
        // The list is published for the session it was read for: a read of a replaced session must not
        // publish its list into the state of the current one.
        val token = _modularStoredPresets.value.sessionToken
        val generation = _modularStoredPresets.value.generation
        val loaded = storedPresets.presets(model)
        _modularStoredPresets.update { state ->
            if (reload != presetReloadGeneration ||
                state.model != model ||
                state.sessionToken != token ||
                state.generation != generation
            ) {
                state
            } else {
                when (loaded) {
                    is StoredQuickPresetsState.Available ->
                        state.copy(presets = loaded.presets, failure = null)
                            .reconciledAppliedMark(loaded.presets)

                    is StoredQuickPresetsState.Failed ->
                        state.copy(
                            presets = emptyList(),
                            failure = loaded.failure,
                            lastApplied = null,
                            lastAppliedRevision = null,
                        )
                }
            }
        }
    }

    private fun readyModularScreen(): Pair<ModularDeviceScreenState, String>? {
        val screen = modularScreenState.value ?: return null
        if (screen.pilotState.view.connection !is ModularPilotConnection.Ready) return null
        val model = screen.pilotState.view.connection.confirmedSnapshot()?.model ?: return null
        return screen to model
    }

    /**
     * Applies the stored preset one displayed card was built for.
     *
     * The action carries the identity of the record the card displayed, so the revision is never looked
     * up again by name and an older callback cannot apply the record the store holds now. An action of
     * another session, another model or a record the screen no longer displays is not run at all; the
     * session stays the authority for the record the store holds.
     */
    fun applyModularStoredPreset(target: ModularStoredPresetActionTarget) {
        val (screen, model) = readyModularScreen() ?: return
        if (modularPhoneLinkBlocked()) return
        val token = screen.pilotState.sessionToken ?: return
        val generation = screen.pilotState.view.generation
        if (target.model != model || target.sessionToken != token || target.generation != generation) return
        if (!_modularStoredPresets.value.admitsStoredPresetTarget(target)) return
        val name = target.name
        val requestedPresetRevision = target.revision
        val attempt = ++presetFeedbackAttempt
        presetApplyAttempt = attempt
        pendingPresetApplyAttempts += attempt
        viewModelScope.launch {
            try {
                val feedback = try {
                    val applied = storedPresets.apply(
                        modularDeviceService,
                        model,
                        name,
                        requestedPresetRevision,
                        token,
                        screen.pilotState.view.revision,
                    )
                    val guarded = applied.outcome.unconfirmedOnPhoneLinkBlock(modularPhoneLinkBlocked())
                    val result = if (guarded === applied.outcome) {
                        applied
                    } else {
                        applied.copy(outcome = guarded, presetRevision = 0L)
                    }
                    _modularStoredPresets.update { state ->
                        val confirmed = result.outcome is ModularPilotWriteOutcome.Applied ||
                            result.outcome is ModularPilotWriteOutcome.AlreadyInState
                        if (!isPendingOnReadyConnection(attempt, target)) {
                            state
                        } else if (attempt != presetApplyAttempt) {
                            // A displaced attempt: a newer attempt already reported. A confirmed result of
                            // this attempt means the device may hold its values while the newer attempt
                            // confirmed nothing, so a mark that names another record cannot be trusted. The
                            // feedback stays with the newer attempt.
                            if (confirmed) {
                                state.copy(lastApplied = null, lastAppliedRevision = null)
                            } else {
                                state
                            }
                        } else {
                            // The mark belongs to one exact record version: the request must have asked
                            // for the version the session applied, and the displayed list must still show
                            // it. An older attempt that is still in flight may be admitted after this one
                            // and leave the device holding its own values, so no mark is set while it is
                            // in flight; a confirmed result of that older attempt clears the mark when it
                            // reports, so the mark stays absent.
                            val markApplies = confirmed &&
                                result.presetRevision == requestedPresetRevision &&
                                state.presets.any { it.name == name && it.revision == result.presetRevision } &&
                                pendingPresetApplyAttempts.none { it < attempt }
                            // A confirmed result that cannot name the record the device holds now makes a
                            // previous mark unreliable: an older attempt may still be admitted after this
                            // one and leave the device holding its own values. Such a mark is cleared
                            // instead of kept, so the screen never shows a record as applied by guess.
                            val clearsPreviousMark = confirmed && !markApplies
                            val nextLastApplied = when {
                                markApplies -> name
                                clearsPreviousMark -> null
                                else -> state.lastApplied
                            }
                            val nextLastAppliedRevision = when {
                                markApplies -> result.presetRevision
                                clearsPreviousMark -> null
                                else -> state.lastAppliedRevision
                            }
                            state.copy(
                                lastApplied = nextLastApplied,
                                lastAppliedRevision = nextLastAppliedRevision,
                            ).withLatestFeedback(
                                attempt,
                                ModularStoredPresetFeedback.Result(name, ModularStoredPresetAction.APPLY, result),
                            )
                        }
                    }
                    val refusal = result.outcome as? ModularPilotWriteOutcome.Rejected
                    if (refusal?.reason == ModularPilotRejection.STALE_STORED_PRESET &&
                        isCurrentPresetAttempt(attempt, target)
                    ) {
                        // The displayed list is behind the store: read it again so the next attempt is
                        // formed from the version the store holds now. A result of a replaced attempt,
                        // session or model must not invalidate the list the current state is loading.
                        // This attempt has reported, so it must not keep a newer attempt from marking
                        // while the list is read again.
                        pendingPresetApplyAttempts -= attempt
                        reloadStoredPresets(model)
                    }
                    return@launch
                } catch (cancellation: CancellationException) {
                    throw cancellation
                } catch (failure: Throwable) {
                    presetOperationFailure(name, ModularStoredPresetAction.APPLY, failure)
                }
                _modularStoredPresets.update { state ->
                    if (isCurrentPresetAttempt(attempt, target)) {
                        state.withLatestFeedback(attempt, feedback)
                    } else {
                        state
                    }
                }
            } finally {
                pendingPresetApplyAttempts -= attempt
            }
        }
    }

    private fun isPendingOnReadyConnection(attempt: Long, target: ModularStoredPresetActionTarget): Boolean {
        if (attempt !in pendingPresetApplyAttempts) return false
        val (screen, model) = readyModularScreen() ?: return false
        val token = screen.pilotState.sessionToken ?: return false
        val generation = screen.pilotState.view.generation
        return model == target.model && token == target.sessionToken && generation == target.generation &&
            isCurrentStoredPresetSession(model, token, generation)
    }

    private fun isCurrentPresetAttempt(attempt: Long, target: ModularStoredPresetActionTarget): Boolean =
        attempt == presetApplyAttempt && isPendingOnReadyConnection(attempt, target)

    /**
     * Whether the screen still shows the session a store write was started for.
     *
     * The connection generation is deliberately not part of this check: a write of the same session can
     * complete after a reconnect, and its new record version is still this session's store.
     */
    private fun isCurrentStoredPresetStore(model: String, token: ModularSessionToken): Boolean {
        val state = _modularStoredPresets.value
        return state.model == model && state.sessionToken == token
    }

    /** Whether the screen still shows the session and model a stored-preset action was started for. */
    private fun isCurrentStoredPresetSession(model: String, token: ModularSessionToken, generation: Long): Boolean {
        val state = _modularStoredPresets.value
        return state.model == model && state.sessionToken == token && state.generation == generation
    }

    fun saveModularStoredPreset(name: String) = runPresetWrite(name, ModularStoredPresetAction.SAVE) {
            screen,
            model,
            token,
        ->
        storedPresets.save(
            modularDeviceService,
            name,
            screen.pilotState.view.revision,
            token,
        )
    }

    fun toggleModularStoredPresetField(name: String, settingId: String, enabled: Boolean) =
        runPresetWrite(name, ModularStoredPresetAction.TOGGLE) { screen, model, token ->
            storedPresets.toggleField(
                modularDeviceService,
                model,
                name,
                settingId,
                enabled,
                screen.pilotState.view.revision,
                token,
            )
        }

    fun deleteModularStoredPreset(name: String) =
        runPresetWrite(name, ModularStoredPresetAction.DELETE, delete = true) { screen, model, token ->
            storedPresets.delete(
                modularDeviceService,
                model,
                name,
                screen.pilotState.view.revision,
                token,
            )
        }

    private fun ModularStoredPresetsUiState.withLatestFeedback(
        attempt: Long,
        result: ModularStoredPresetFeedback,
    ): ModularStoredPresetsUiState = if (attempt == presetFeedbackAttempt) {
        copy(feedback = result, feedbackAttempt = attempt)
    } else {
        this
    }

    fun dismissModularPresetFeedback(displayedAttempt: Long) {
        // Closing a card only dismisses that publication. Another action may already be pending.
        _modularStoredPresets.update { state ->
            if (state.feedbackAttempt == displayedAttempt) {
                state.copy(feedback = null, feedbackAttempt = null)
            } else {
                state
            }
        }
    }

    private fun runPresetWrite(
        name: String,
        action: ModularStoredPresetAction,
        delete: Boolean = false,
        write: suspend (ModularDeviceScreenState, String, ModularSessionToken) -> ModularWriteResult,
    ) {
        val (screen, model) = readyModularScreen() ?: return
        if (modularPhoneLinkBlocked()) return
        val token = screen.pilotState.sessionToken ?: return
        val generation = screen.pilotState.view.generation
        val attempt = ++presetFeedbackAttempt
        viewModelScope.launch {
            val feedback = try {
                val appliedToStore = write(screen, model, token).toPilotWriteOutcome()
                val outcome = appliedToStore.unconfirmedOnPhoneLinkBlock(modularPhoneLinkBlocked())
                var cleanupFailed = false
                // A confirmed store deletion invalidates its slots even if the link went away before
                // the callback. The gate still controls what feedback the screen can show.
                if (outcome is ModularPilotWriteOutcome.Applied ||
                    (delete && appliedToStore is ModularPilotWriteOutcome.Applied)
                ) {
                    if (delete) {
                        try {
                            clearQuickPresetSlots(quickPresetSlotDao, model, name)
                        } catch (cancellation: CancellationException) {
                            throw cancellation
                        } catch (_: Throwable) {
                            cleanupFailed = true
                        }
                    }
                    // A saved, edited or deleted record publishes a new record version without a
                    // device revision. Even if slot cleanup failed, the notification filters names
                    // against the updated library, so its buttons are rebuilt from it. A result of a
                    // replaced session must not rebuild the surfaces or the list of the current one, but
                    // a reconnect of the same session still shows this session's store.
                    if (isCurrentStoredPresetStore(model, token)) {
                        modularPilotSurfacePresenter.refresh()
                        reloadStoredPresets(model)
                    }
                }
                if (cleanupFailed) {
                    ModularStoredPresetFeedback.Failure(
                        name,
                        action,
                        ModularPilotOperationError.LOCAL_STORAGE_UNAVAILABLE,
                    )
                } else {
                    ModularStoredPresetFeedback.Result(
                        name,
                        action,
                        ModularPilotStoredPresetResult(outcome, 0, 0L),
                    )
                }
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (failure: Throwable) {
                presetOperationFailure(name, action, failure)
            }
            _modularStoredPresets.update { state ->
                // Only the versioned reload reconciles the mark. A deleted name may already
                // have been saved and applied again while cleanup or the read was pending.
                if (isCurrentStoredPresetSession(model, token, generation)) {
                    state.withLatestFeedback(attempt, feedback)
                } else {
                    state
                }
            }
        }
    }

    private fun presetOperationFailure(
        name: String,
        action: ModularStoredPresetAction,
        failure: Throwable,
    ): ModularStoredPresetFeedback = when (failure) {
        is ModularServiceException -> ModularStoredPresetFeedback.Failure(
            name,
            action,
            failure.toPilotOperationError(),
        )

        is ModularSessionReplacedException -> ModularStoredPresetFeedback.Result(
            name,
            action,
            ModularPilotStoredPresetResult(
                ModularPilotWriteOutcome.Rejected(ModularPilotRejection.STALE_SESSION),
                0,
                0L,
            ),
        )

        is ModularSessionNotOpenException -> ModularStoredPresetFeedback.Failure(
            name,
            action,
            ModularPilotOperationError.NOT_OPEN,
        )

        else -> ModularStoredPresetFeedback.Failure(
            name,
            action,
            ModularPilotOperationError.NOT_READY,
        )
    }

    fun setModularPeerAction(displayed: ModularPilotState, peer: ModularPilotPeer, action: ModularPilotPeerAction) {
        if (modularPhoneLinkBlocked()) return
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

    fun refreshModularPeers(displayed: ModularPilotState) {
        if (displayed.view.connection !is ModularPilotConnection.Ready) return
        modularWriter.submitPeerRefresh(displayed) { revision, sessionToken ->
            modularDeviceService.refreshPeers(revision, sessionToken).toPilotWriteOutcome()
        }
    }

    /**
     * Re-reads the remembered-source list for the automatic loop of the Sources screen.
     *
     * The read stays silent and is skipped while this writer is busy; the result tells the loop
     * whether it may keep polling.
     */
    suspend fun refreshModularPeersAutomatically(displayed: ModularPilotState): Boolean {
        if (displayed.view.connection !is ModularPilotConnection.Ready) return true
        return modularWriter.refreshPeersForLoop(displayed) { revision, sessionToken ->
            modularDeviceService.refreshPeers(revision, sessionToken).toPilotWriteOutcome()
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
            retryModularConnection(modular)
            return
        }
        lastSelectedMacAddress?.let { macAddress ->
            if (preferences.modularSession) selectModularDevice(macAddress) else selectDevice(macAddress)
        }
    }

    internal fun retryModularConnection(displayed: ModularDeviceScreenState) {
        val state = displayed.pilotState
        if (modularCoordinator.pilotState.value.sequence != state.sequence) return
        val view = state.view
        val connection = view.connection
        if (connection is ModularPilotConnection.Reconnecting || connection is ModularPilotConnection.ReadOnly ||
            (connection is ModularPilotConnection.Ready && view.peerReadRequiresReconnect)
        ) {
            // These states still own a session or attempt. Retry starts fresh synchronization.
            modularCoordinator.requestSessionReopen(expectedRevision = state.sequence)
        } else {
            modularCoordinator.requestSessionOpen(expectedRevision = state.sequence)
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
        phoneLinkMonitor.stop()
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

/**
 * Removes the notification slots of a deleted stored preset in both model spellings.
 *
 * Older slots store the legacy model key (`SoundcoreA3954`) while newer ones use the public code
 * (`A3954`); deleting both spellings keeps a removed preset from lingering in a notification slot
 * regardless of which client wrote it.
 */
internal suspend fun clearQuickPresetSlots(dao: QuickPresetSlotDao, model: String, name: String) {
    dao.deleteByName(legacyDeviceModelKey(model), name)
    dao.deleteByName(model, name)
}
