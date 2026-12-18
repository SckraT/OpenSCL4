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

/** The modular session owned by the bound service, together with the saved target used for navigation only. */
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
    )
    val modularPendingWrites: StateFlow<Map<String, PendingSettingWrite>> = modularWriter.pendingWrites
    val modularWriteFeedback = modularWriter.feedback

    private val _modularStoredPresets = MutableStateFlow(ModularStoredPresetsUiState())
    val modularStoredPresets: StateFlow<ModularStoredPresetsUiState> = _modularStoredPresets.asStateFlow()

    /**
     * Monotonic identity of the latest stored-preset apply attempt.
     *
     * A result carries the attempt it belongs to, so a late result of an older attempt can never
     * overwrite the feedback or the applied mark of a newer attempt.
     */
    private var presetApplyAttempt = 0L

    /**
     * Every apply attempt that has not reported yet.
     *
     * An older attempt can still be admitted after a newer one when the newer one changed no
     * device revision, so the device may end up holding the older attempt's values. A mark is
     * therefore not set while an older attempt is still in flight, and the older result is
     * discarded when it reports, so no mark names a record the device may not hold. The screen
     * calls this on the main thread, which is also the dispatcher of the view-model scope, so the
     * set needs no further synchronisation.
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

    /** Publishes one live equalizer curve for the snapshot the bands were displayed from. */
    fun setModularLiveEqualizer(values: List<Short>) {
        val screen = modularScreenState.value ?: return
        modularWriter.submitLiveEqualizer(screen.pilotState, values)
    }

    init {
        viewModelScope.launch {
            modularScreenState.collect { screen ->
                val connection = screen?.pilotState?.view?.connection
                val model = connection?.confirmedSnapshot()?.model
                val token = screen?.pilotState?.sessionToken
                val generation = screen?.pilotState?.view?.generation
                val current = _modularStoredPresets.value
                if (model != current.model) {
                    // Another model is another library: an application still in flight for the
                    // previous model must neither mark nor keep the new one waiting.
                    presetApplyAttempt += 1
                    pendingPresetApplyAttempts.clear()
                    _modularStoredPresets.value = ModularStoredPresetsUiState(
                        model = model,
                        sessionToken = token,
                        generation = generation,
                    )
                    if (model != null) reloadStoredPresets(model)
                } else if (token != current.sessionToken || generation != current.generation) {
                    // A new device or connection of the same model is a new session: the previous
                    // device's applied mark and result must not carry over.
                    presetApplyAttempt += 1
                    pendingPresetApplyAttempts.clear()
                    _modularStoredPresets.update {
                        it.copy(
                            sessionToken = token,
                            generation = generation,
                            lastApplied = null,
                            lastAppliedRevision = null,
                            feedback = null,
                        )
                    }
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
        val loaded = storedPresets.presets(model)
        _modularStoredPresets.update { state ->
            if (reload != presetReloadGeneration || state.model != model) {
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

    fun applyModularStoredPreset(name: String) {
        val (screen, model) = readyModularScreen() ?: return
        val token = screen.pilotState.sessionToken ?: return
        val generation = screen.pilotState.view.generation
        val current = _modularStoredPresets.value
        if (current.model != model) return
        val preset = current.presets.firstOrNull { it.name == name } ?: return
        val requestedPresetRevision = preset.revision
        val attempt = ++presetApplyAttempt
        pendingPresetApplyAttempts += attempt
        viewModelScope.launch {
            try {
                val feedback = try {
                    val result = storedPresets.apply(
                        modularDeviceService,
                        model,
                        name,
                        requestedPresetRevision,
                        token,
                        screen.pilotState.view.revision,
                    )
                    _modularStoredPresets.update { state ->
                        if (attempt != presetApplyAttempt ||
                            state.model != model ||
                            state.sessionToken != token ||
                            state.generation != generation
                        ) {
                            state
                        } else {
                            val confirmed = result.outcome is ModularPilotWriteOutcome.Applied ||
                                result.outcome is ModularPilotWriteOutcome.AlreadyInState
                            // The mark belongs to one exact record version: the request must have asked
                            // for the version the session applied, and the displayed list must still show
                            // it. An older attempt that is still in flight may be admitted after this one
                            // and leave the device holding its own values, so no mark is set while it is
                            // in flight; its own result is discarded, so the mark stays absent.
                            val markApplies = confirmed &&
                                result.presetRevision == requestedPresetRevision &&
                                state.presets.any { it.name == name && it.revision == result.presetRevision } &&
                                pendingPresetApplyAttempts.none { it < attempt }
                            state.copy(
                                lastApplied = if (markApplies) name else state.lastApplied,
                                lastAppliedRevision = if (markApplies) {
                                    result.presetRevision
                                } else {
                                    state.lastAppliedRevision
                                },
                                feedback = ModularStoredPresetFeedback.Result(
                                    name,
                                    ModularStoredPresetAction.APPLY,
                                    result,
                                ),
                            )
                        }
                    }
                    val refusal = result.outcome as? ModularPilotWriteOutcome.Rejected
                    if (refusal?.reason == ModularPilotRejection.STALE_STORED_PRESET) {
                        // The displayed list is behind the store: read it again so the next attempt
                        // is formed from the version the store holds now.
                        reloadStoredPresets(model)
                    }
                    return@launch
                } catch (cancellation: CancellationException) {
                    throw cancellation
                } catch (failure: Throwable) {
                    presetOperationFailure(name, ModularStoredPresetAction.APPLY, failure)
                }
                _modularStoredPresets.update { state ->
                    if (attempt == presetApplyAttempt &&
                        state.model == model &&
                        state.sessionToken == token &&
                        state.generation == generation
                    ) {
                        state.copy(feedback = feedback)
                    } else {
                        state
                    }
                }
            } finally {
                pendingPresetApplyAttempts -= attempt
            }
        }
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

    fun dismissModularPresetFeedback() {
        _modularStoredPresets.update { it.copy(feedback = null) }
    }

    private fun runPresetWrite(
        name: String,
        action: ModularStoredPresetAction,
        delete: Boolean = false,
        write: suspend (ModularDeviceScreenState, String, ModularSessionToken) -> ModularWriteResult,
    ) {
        val (screen, model) = readyModularScreen() ?: return
        val token = screen.pilotState.sessionToken ?: return
        val generation = screen.pilotState.view.generation
        viewModelScope.launch {
            var deletedInStore = false
            val feedback = try {
                val result = write(screen, model, token)
                var cleanupFailed = false
                if (result is ModularWriteResult.Applied) {
                    if (delete) {
                        deletedInStore = true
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
                    // against the updated library, so its buttons are rebuilt from it.
                    modularPilotSurfacePresenter.refresh()
                    reloadStoredPresets(model)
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
                        ModularPilotStoredPresetResult(result.toPilotWriteOutcome(), 0, 0L),
                    )
                }
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (failure: Throwable) {
                presetOperationFailure(name, action, failure)
            }
            _modularStoredPresets.update { state ->
                if (state.model != model ||
                    state.sessionToken != token ||
                    state.generation != generation
                ) {
                    state
                } else {
                    val clearsApplied = deletedInStore && state.lastApplied == name
                    state.copy(
                        lastApplied = if (clearsApplied) null else state.lastApplied,
                        lastAppliedRevision = if (clearsApplied) null else state.lastAppliedRevision,
                        feedback = feedback,
                    )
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
