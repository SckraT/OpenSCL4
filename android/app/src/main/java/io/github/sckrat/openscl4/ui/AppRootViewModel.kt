package io.github.sckrat.openscl4.ui

import android.app.Application
import android.util.Log
import android.widget.Toast
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import dagger.hilt.android.lifecycle.HiltViewModel
import io.github.sckrat.openscl4.R
import io.github.sckrat.openscl4.android.IntentFactory
import io.github.sckrat.openscl4.features.autoconnect.AutoConnectCoordinator
import io.github.sckrat.openscl4.features.equalizer.storage.LegacyEqualizerProfile
import io.github.sckrat.openscl4.features.equalizer.storage.LegacyEqualizerProfileDao
import io.github.sckrat.openscl4.features.modular.DeviceSessionState
import io.github.sckrat.openscl4.features.modular.DeviceSurfacePresenter
import io.github.sckrat.openscl4.features.modular.ModularDeviceService
import io.github.sckrat.openscl4.features.modular.ModularSessionNotOpenException
import io.github.sckrat.openscl4.features.modular.ModularSessionReplacedException
import io.github.sckrat.openscl4.features.modular.ModularSessionToken
import io.github.sckrat.openscl4.features.modular.ModularSettingsWriter
import io.github.sckrat.openscl4.features.modular.SavedDevicesCatalog
import io.github.sckrat.openscl4.features.modular.SavedDevicesCatalogException
import io.github.sckrat.openscl4.features.modular.SessionConnection
import io.github.sckrat.openscl4.features.modular.SessionOperationError
import io.github.sckrat.openscl4.features.modular.SessionPeer
import io.github.sckrat.openscl4.features.modular.SessionPeerAction
import io.github.sckrat.openscl4.features.modular.SessionRejection
import io.github.sckrat.openscl4.features.modular.SessionStoredPresetResult
import io.github.sckrat.openscl4.features.modular.SessionWriteOutcome
import io.github.sckrat.openscl4.features.modular.StoredQuickPresetFailure
import io.github.sckrat.openscl4.features.modular.StoredQuickPresetIdentities
import io.github.sckrat.openscl4.features.modular.StoredQuickPresetIdentity
import io.github.sckrat.openscl4.features.modular.StoredQuickPresetLibrary
import io.github.sckrat.openscl4.features.modular.StoredQuickPresetTarget
import io.github.sckrat.openscl4.features.modular.StoredQuickPresetsState
import io.github.sckrat.openscl4.features.modular.confirmedSnapshot
import io.github.sckrat.openscl4.features.modular.legacyDeviceModelKey
import io.github.sckrat.openscl4.features.modular.toBinding
import io.github.sckrat.openscl4.features.modular.toSessionLiveEqualizerOutcome
import io.github.sckrat.openscl4.features.modular.toSessionOperationError
import io.github.sckrat.openscl4.features.modular.toSessionWriteOutcome
import io.github.sckrat.openscl4.features.modular.unconfirmedOnPhoneLinkBlock
import io.github.sckrat.openscl4.features.phonelink.PhoneLinkControlGate
import io.github.sckrat.openscl4.features.phonelink.PhoneLinkMonitor
import io.github.sckrat.openscl4.features.phonelink.PhoneLinkSignals
import io.github.sckrat.openscl4.features.soundcoredevice.service.DeviceService
import io.github.sckrat.openscl4.features.soundcoredevice.service.DeviceStartSource
import io.github.sckrat.openscl4.features.statusnotification.storage.FeaturedSettingSlot
import io.github.sckrat.openscl4.features.statusnotification.storage.FeaturedSettingSlotDao
import io.github.sckrat.openscl4.features.statusnotification.storage.QuickPresetSlot
import io.github.sckrat.openscl4.features.statusnotification.storage.QuickPresetSlotDao
import io.github.sckrat.openscl4.features.whatsnew.Version2BreakingChangesMessage
import io.github.sckrat.openscl4.lib.bindings.ModularServiceException
import io.github.sckrat.openscl4.lib.bindings.ModularStoredPresetTarget
import io.github.sckrat.openscl4.lib.bindings.ModularWriteResult
import io.github.sckrat.openscl4.lib.wrapper.QuickPreset
import io.github.sckrat.openscl4.lib.wrapper.Value
import io.github.sckrat.openscl4.ui.utils.ToastHandler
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
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/**
 * A modular session shown by the UI, together with its address: the session owned by the bound service
 * with the saved target used for navigation only, or the live session the application coordinator owns
 * on a cold start.
 */
data class ModularDeviceScreenState(val address: String?, val sessionState: DeviceSessionState)

/** Which stored quick-preset action produced [ModularStoredPresetFeedback]. */
enum class ModularStoredPresetAction { APPLY, SAVE, SET_FIELD_ENABLED, DELETE }

/** The typed result of one stored quick-preset action. */
sealed interface ModularStoredPresetFeedback {
    val name: String
    val action: ModularStoredPresetAction

    data class Result(
        override val name: String,
        override val action: ModularStoredPresetAction,
        val result: SessionStoredPresetResult,
    ) : ModularStoredPresetFeedback

    data class Failure(
        override val name: String,
        override val action: ModularStoredPresetAction,
        val failure: SessionOperationError,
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

private fun ModularStoredPresetsUiState.withAppliedPreset(
    record: StoredQuickPresetIdentity?,
): ModularStoredPresetsUiState = copy(lastApplied = record?.name, lastAppliedRevision = record?.revision)
    .reconciledAppliedMark(presets)

/**
 * The stored record a displayed apply, field edit, or delete action was built for.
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
internal fun List<QuickPreset>.applyStoredQuickPresetByName(
    applyStoredQuickPreset: (QuickPreset) -> Unit,
): (String) -> Unit = { name -> displayedStoredPreset(name)?.let(applyStoredQuickPreset) }

/**
 * The apply action of one composition.
 *
 * The action carries the identity of the record that composition displayed, so a callback of an older
 * card keeps that identity instead of reading the state as it is when the click arrives. The root
 * screen and the Compose boundary test build the action with this one function.
 */
internal fun ModularStoredPresetsUiState.applyStoredQuickPresetAction(
    applyStoredQuickPreset: (ModularStoredPresetActionTarget) -> Unit,
): (QuickPreset) -> Unit = { preset -> storedPresetTarget(preset)?.let(applyStoredQuickPreset) }

/**
 * Whether the screen still shows the session and the record a card action was composed for.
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
class AppRootViewModel @Inject constructor(
    private val application: Application,
    private val intentFactory: IntentFactory,
    private val quickPresetSlotDao: QuickPresetSlotDao,
    private val featuredSettingSlotDao: FeaturedSettingSlotDao,
    private val legacyEqualizerProfileDao: LegacyEqualizerProfileDao,
    private val phoneLinkMonitor: PhoneLinkMonitor,
    private val modularDeviceService: ModularDeviceService,
    private val modularCoordinator: AutoConnectCoordinator,
    private val deviceSurfacePresenter: DeviceSurfacePresenter,
    private val savedDevices: SavedDevicesCatalog,
    private val storedPresets: StoredQuickPresetLibrary,
    val version2BreakingChangesMessage: Version2BreakingChangesMessage,
    val toastHandler: ToastHandler = ToastHandler(),
) : AndroidViewModel(application) {
    private var isDeviceServiceBound = false
    private var lastSelectedMacAddress: String? = null
    private val _connectingAddress = MutableStateFlow<String?>(null)
    val connectingAddress: StateFlow<String?> = _connectingAddress.asStateFlow()

    // Both transitions run on Main. Publish immediately so onCleared can reset progress after its scope is canceled.
    private var restoredRetry: RestoredRetry? = null
        set(value) {
            field = value
            _connectingAddress.value = pendingSelectionAddress ?: value?.address
        }
    private var pendingSelectionAddress: String? = null
        set(value) {
            field = value
            _connectingAddress.value = value ?: restoredRetry?.address
        }
    private val deviceServiceConnection = DeviceServiceConnection { unbindDeviceService() }
    private val modularSelectionState = MutableStateFlow<ModularSelection?>(null)

    private val modularWriter = ModularSettingsWriter(
        scope = viewModelScope,
        sessionState = modularCoordinator.sessionState,
        writeSetting = { settingId, value, snapshotRevision, sessionToken ->
            modularDeviceService.writeSetting(settingId, value, snapshotRevision, sessionToken).toSessionWriteOutcome()
        },
        setLiveEqualizerOnDevice = { value, snapshotRevision, sessionToken ->
            modularDeviceService.setLiveEqualizer(value, snapshotRevision, sessionToken).toSessionLiveEqualizerOutcome()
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

    // A newer store action supersedes screen feedback, independently of a session confirmation.
    private var presetFeedbackAttempt = 0L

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
     * The service address and the coordinator's campaign may arrive in either order. The campaign
     * identifies its saved target even before discovery finishes, so an address update cannot give
     * another device's snapshot to the selected card.
     */
    val modularScreenState: StateFlow<ModularDeviceScreenState?> = combine(
        deviceServiceConnection.sessionStateFlow,
        deviceServiceConnection.modularTargetAddressFlow,
        modularSelectionState,
    ) { state, target, selection ->
        if (state == null || target == null || state.view.connection is SessionConnection.Closed) {
            return@combine null
        }
        val address = selection?.address ?: target
        if (!sameModularTarget(target, address) || state.savedTarget?.matches(address) != true) {
            return@combine null
        }
        if (selection != null &&
            (state.targetKey <= selection.startTargetKey || state.sequence <= selection.startSequence)
        ) {
            return@combine null
        }
        ModularDeviceScreenState(address, state)
    }.stateIn(viewModelScope, SharingStarted.Eagerly, null)

    /**
     * A live modular session the application coordinator still owns while this view model has no bound
     * target yet, such as on a cold start of the Activity. Derived from the application-scoped coordinator
     * rather than the service binding; the virtual demo and a closed session are excluded.
     */
    val modularLiveSessionState: StateFlow<ModularDeviceScreenState?> = modularCoordinator.sessionState
        .map { state -> liveModularSession(state, modularCoordinator.activeTargetAddress()) }
        .stateIn(
            viewModelScope,
            SharingStarted.Eagerly,
            // The coordinator already owns the session when this view model is created on a cold start, so the
            // first composition of the list must not wait for the first emission.
            liveModularSession(modularCoordinator.sessionState.value, modularCoordinator.activeTargetAddress()),
        )

    private fun liveModularSession(state: DeviceSessionState, activeTargetAddress: String?): ModularDeviceScreenState? {
        if (activeTargetAddress.isNullOrBlank() || state.savedTarget?.matches(activeTargetAddress) != true ||
            state.view.connection is SessionConnection.Closed
        ) {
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
        modularScreenState.value?.sessionState?.view?.connection?.confirmedSnapshot()?.model
            ?.let(::legacyDeviceModelKey)

    /** Featured-setting slots of the displayed model, in the same Room rows the notification uses. */
    val modularFeaturedSettingSlots: StateFlow<List<String?>> = modularScreenState
        .map { it?.sessionState?.view?.connection?.confirmedSnapshot()?.model?.let(::legacyDeviceModelKey) }
        .distinctUntilChanged()
        .flatMapLatest { model ->
            if (model == null) flowOf(emptyList()) else featuredSettingSlotDao.allSettingIds(model)
        }
        .map { slots -> List(2) { slots.getOrNull(it) } }
        .stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), listOf(null, null))

    /** Quick-preset slots of the displayed model, in the same Room rows the notification uses. */
    val modularQuickPresetSlots: StateFlow<List<String?>> = modularScreenState
        .map { it?.sessionState?.view?.connection?.confirmedSnapshot()?.model?.let(::legacyDeviceModelKey) }
        .distinctUntilChanged()
        .flatMapLatest { model ->
            if (model == null) flowOf(emptyList()) else quickPresetSlotDao.allNames(model)
        }
        .map { slots -> List(2) { slots.getOrNull(it) } }
        .stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), listOf(null, null))

    fun refreshNotification() = deviceSurfacePresenter.refresh()

    fun setModularFeaturedSettingSlot(index: Int, settingId: String?) {
        val model = modularSlotModel() ?: return
        viewModelScope.launch {
            if (settingId == null) {
                featuredSettingSlotDao.delete(model, index)
            } else {
                featuredSettingSlotDao.upsert(FeaturedSettingSlot(model, index, settingId))
            }
            deviceSurfacePresenter.refresh()
        }
    }

    // A name can be reused as soon as the Rust store commits a deletion. Finish both Room
    // deletions before a local save or slot assignment can reuse that name.
    private val presetWrites = Mutex()

    fun setModularQuickPresetSlot(index: Int, name: String?) {
        val model = modularSlotModel() ?: return
        viewModelScope.launch {
            presetWrites.withLock {
                if (name == null) {
                    quickPresetSlotDao.delete(model, index)
                } else {
                    quickPresetSlotDao.upsert(QuickPresetSlot(model, index, name))
                }
            }
            deviceSurfacePresenter.refresh()
        }
    }

    private data class ModularSelection(val address: String, val startSequence: Long, val startTargetKey: Long)

    private class RestoredRetry(val address: String, val sequence: Long)

    companion object {
        const val TAG = "AppRootViewModel"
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
            modularCoordinator.sessionState.collect { state ->
                val retry = restoredRetry
                if (retry != null && state.sequence > retry.sequence) restoredRetry = null
                val selection = modularSelectionState.value
                if (selection != null && state.targetKey > selection.startTargetKey &&
                    state.savedTarget?.matches(selection.address) == true &&
                    (
                        state.view.connection is SessionConnection.Failed ||
                            state.view.connection is SessionConnection.Closed
                        )
                ) {
                    pendingSelectionAddress = null
                }
            }
        }

        viewModelScope.launch {
            modularScreenState.collect { screen ->
                val address = screen?.address ?: return@collect
                val selection = modularSelectionState.value
                if (!sameModularTarget(address, deviceServiceConnection.modularTargetAddressFlow.value) ||
                    modularCoordinator.sessionState.value.savedTarget?.matches(address) != true ||
                    (selection != null && !sameModularTarget(address, selection.address))
                ) {
                    return@collect
                }
                // A service started by Android can reach this screen without a manual selection in this view model.
                lastSelectedMacAddress = address
                if (sameModularTarget(address, pendingSelectionAddress)) {
                    pendingSelectionAddress = null
                }
            }
        }
    }

    fun selectDevice(macAddress: String) {
        val pendingAddress = pendingSelectionAddress
        if (sameModularTarget(pendingAddress, macAddress)) {
            restoredRetry = null
            return
        }
        val current = modularCoordinator.sessionState.value
        val targetAddress = deviceServiceConnection.modularTargetAddressFlow.value
        val sameTarget =
            sameModularTarget(targetAddress, macAddress) && current.savedTarget?.matches(macAddress) == true

        // The binding can still report this target while a different service start is in flight.
        // Send a new start to supersede the pending request before adopting the bound target.
        if (pendingAddress == null && sameTarget && current.view.connection !is SessionConnection.Closed) {
            restoredRetry = null
            // Keep the bound state until the coordinator publishes the result of a retry. The revision guard may
            // refuse a queued retry after a close, so it must not leave a local Connecting marker behind.
            modularSelectionState.value = ModularSelection(macAddress, current.sequence - 1, current.targetKey - 1)
            lastSelectedMacAddress = macAddress
            bindDeviceService()
            if (!current.awaitingAudioProfile && current.view.connection is SessionConnection.Failed) {
                modularWriter.resetForNewSelection()
                modularCoordinator.requestSessionOpen(expectedRevision = current.sequence)
            }
            return
        }

        modularSelectionState.value = ModularSelection(macAddress, current.sequence, current.targetKey)
        modularWriter.resetForNewSelection()
        lastSelectedMacAddress = macAddress
        pendingSelectionAddress = macAddress
        restoredRetry = null
        val intent = intentFactory(application, DeviceService::class.java)
        intent.putExtra(DeviceService.INTENT_EXTRA_MAC_ADDRESS, macAddress)
        DeviceService.stampSelectionStart(intent, DeviceStartSource.APP)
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

    fun submitSettingWrites(displayed: ModularDeviceScreenState, settingValues: List<Pair<String, Value>>) {
        if (!canWriteDisplayedSettings(displayed)) return
        modularWriter.submitSettingWrites(displayed.sessionState, settingValues)
    }

    /** Publishes one live equalizer curve for the snapshot the bands were displayed from. */
    fun setLiveEqualizer(displayed: ModularDeviceScreenState, values: List<Short>) {
        if (!canWriteDisplayedSettings(displayed)) return
        modularWriter.setLiveEqualizer(displayed.sessionState, values)
    }

    private fun canWriteDisplayedSettings(displayed: ModularDeviceScreenState): Boolean =
        displayed == modularScreenState.value &&
            displayed.sessionState.sequence == modularCoordinator.sessionState.value.sequence &&
            displayed.sessionState.view.connection is SessionConnection.Ready &&
            !modularPhoneLinkBlocked()

    private fun modularPhoneLinkBlocked(): Boolean {
        updatePhoneLinkBlocked(phoneLinkMonitor.snapshot.value)
        return _phoneLinkBlockedState.value
    }

    /**
     * A lost phone link invalidates the currently displayed Ready session too.
     * After the link returns, a newly synchronized session must be Ready to clear the block.
     *
     * The gate reads the same shared session state and uses the same session token as
     * the service, demo view model and surface presenter, so every owner derives its block from one
     * fact rather than from an owner-specific marker.
     */
    @Synchronized
    private fun updatePhoneLinkBlocked(signals: PhoneLinkSignals) {
        val current = modularCoordinator.sessionState.value
        val ready = current.view.connection is SessionConnection.Ready
        val freshness = phoneLinkGate.update(
            signals = signals,
            address = modularCoordinator.activeTargetAddress(),
            liveSession = ready,
            sessionToken = current.sessionToken,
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
                val connection = screen?.sessionState?.view?.connection
                val model = connection?.confirmedSnapshot()?.model
                val token = screen?.sessionState?.sessionToken
                val generation = screen?.sessionState?.view?.generation
                val current = _modularStoredPresets.value
                val replaced = model != current.model || token != current.sessionToken ||
                    generation != current.generation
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
                } else {
                    _modularStoredPresets.update { it.withAppliedPreset(screen?.sessionState?.lastAppliedPreset) }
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
        val applications = modularCoordinator.presetApplications
        val through = applications.beforeLibraryRead()
        val loaded = storedPresets.presets(model)
        val current = _modularStoredPresets.value
        if (reload != presetReloadGeneration || current.model != model ||
            current.sessionToken != token || current.generation != generation
        ) {
            return
        }
        val records = (loaded as? StoredQuickPresetsState.Available)?.presets.orEmpty()
        applications.reconcile(model, through) { record ->
            records.any { it.name == record.name && it.revision == record.revision }
        }
        val mark = modularScreenState.value?.sessionState?.lastAppliedPreset
        _modularStoredPresets.update { state ->
            state.copy(
                presets = records,
                failure = (loaded as? StoredQuickPresetsState.Failed)?.failure,
            ).withAppliedPreset(mark)
        }
    }

    private fun readyModularScreen(): Pair<ModularDeviceScreenState, String>? {
        val screen = modularScreenState.value ?: return null
        if (screen.sessionState.view.connection !is SessionConnection.Ready) return null
        val model = screen.sessionState.view.connection.confirmedSnapshot()?.model ?: return null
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
    fun applyStoredQuickPreset(target: ModularStoredPresetActionTarget) {
        val (screen, model) = readyModularScreen() ?: return
        if (modularPhoneLinkBlocked()) return
        val token = screen.sessionState.sessionToken ?: return
        val generation = screen.sessionState.view.generation
        if (target.model != model || target.sessionToken != token || target.generation != generation) return
        if (!_modularStoredPresets.value.admitsStoredPresetTarget(target)) return
        val name = target.name
        val attempt = ++presetFeedbackAttempt
        viewModelScope.launch {
            val feedback = try {
                val result = modularCoordinator.presetApplications.applyStoredQuickPreset(
                    storedPresets,
                    StoredQuickPresetTarget(model, name, target.revision, token, generation),
                    screen.sessionState.view.revision,
                    ::modularPhoneLinkBlocked,
                ) ?: return@launch
                ModularStoredPresetFeedback.Result(name, ModularStoredPresetAction.APPLY, result)
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (failure: Throwable) {
                presetOperationFailure(name, ModularStoredPresetAction.APPLY, failure)
            }
            if (attempt != presetFeedbackAttempt || readyModularScreen() == null ||
                !isCurrentStoredPresetSession(model, token, generation)
            ) {
                return@launch
            }
            _modularStoredPresets.update { it.withLatestFeedback(attempt, feedback) }
            val outcome = (feedback as? ModularStoredPresetFeedback.Result)?.result?.outcome
            if (outcome is SessionWriteOutcome.Rejected &&
                outcome.reason == SessionRejection.STALE_STORED_PRESET
            ) {
                reloadStoredPresets(model)
            }
        }
    }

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

    fun saveQuickPreset(name: String) = runPresetWrite(name, ModularStoredPresetAction.SAVE) {
            screen,
            model,
            token,
        ->
        storedPresets.saveQuickPreset(
            modularDeviceService,
            name,
            screen.sessionState.view.revision,
            token,
        )
    }

    fun setQuickPresetFieldEnabled(target: ModularStoredPresetActionTarget, settingId: String, enabled: Boolean) =
        runPresetWrite(target.name, ModularStoredPresetAction.SET_FIELD_ENABLED, target) { screen, _, token ->
            storedPresets.setQuickPresetFieldEnabled(
                modularDeviceService,
                target.toBridgeTarget(),
                settingId,
                enabled,
                screen.sessionState.view.revision,
                token,
            )
        }

    fun deleteQuickPreset(target: ModularStoredPresetActionTarget) =
        runPresetWrite(target.name, ModularStoredPresetAction.DELETE, target) { screen, _, token ->
            storedPresets.deleteQuickPreset(
                modularDeviceService,
                target.toBridgeTarget(),
                screen.sessionState.view.revision,
                token,
            )
        }

    private fun ModularStoredPresetActionTarget.toBridgeTarget() = ModularStoredPresetTarget(
        model = model,
        name = name,
        presetRevision = revision.toULong(),
        generation = requireNotNull(generation).toULong(),
    )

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

    /** A delayed acknowledgement must not clear the Room slots of a replacement with the same name. */
    private suspend fun clearSlotsIfStillDeleted(model: String, name: String): Boolean =
        when (val records = storedPresets.identities(model)) {
            is StoredQuickPresetIdentities.Failed -> false

            is StoredQuickPresetIdentities.Available -> {
                if (records.identities.none { it.name == name }) {
                    clearQuickPresetSlots(quickPresetSlotDao, model, name)
                }
                true
            }
        }

    private fun runPresetWrite(
        name: String,
        action: ModularStoredPresetAction,
        target: ModularStoredPresetActionTarget? = null,
        write: suspend (ModularDeviceScreenState, String, ModularSessionToken) -> ModularWriteResult,
    ) {
        val (screen, model) = readyModularScreen() ?: return
        if (modularPhoneLinkBlocked()) return
        val token = screen.sessionState.sessionToken ?: return
        val generation = screen.sessionState.view.generation
        val attempt = ++presetFeedbackAttempt
        val delete = action == ModularStoredPresetAction.DELETE
        viewModelScope.launch {
            val feedback = try {
                var cleanupFailed = false
                val appliedToStore = presetWrites.withLock {
                    val wrongConnection = target != null &&
                        (target.model != model || target.sessionToken != token || target.generation != generation)
                    if (wrongConnection || !isCurrentStoredPresetSession(model, token, generation)) {
                        return@withLock SessionWriteOutcome.Rejected(SessionRejection.STALE_SESSION)
                    }
                    if (target != null && !_modularStoredPresets.value.admitsStoredPresetTarget(target)) {
                        return@withLock SessionWriteOutcome.Rejected(SessionRejection.STALE_STORED_PRESET)
                    }
                    if (modularPhoneLinkBlocked()) return@launch
                    val result = write(screen, model, token).toSessionWriteOutcome()
                    if (delete && result is SessionWriteOutcome.Applied) {
                        try {
                            cleanupFailed = !clearSlotsIfStillDeleted(model, name)
                        } catch (cancellation: CancellationException) {
                            throw cancellation
                        } catch (_: Throwable) {
                            cleanupFailed = true
                        }
                    }
                    result
                }
                if (appliedToStore is SessionWriteOutcome.Rejected &&
                    appliedToStore.reason == SessionRejection.STALE_STORED_PRESET &&
                    attempt == presetFeedbackAttempt && isCurrentStoredPresetSession(model, token, generation)
                ) {
                    reloadStoredPresets(model)
                }
                val outcome = appliedToStore.unconfirmedOnPhoneLinkBlock(modularPhoneLinkBlocked())
                // A confirmed local edit still invalidates the displayed record and notification
                // even if the phone link went away before the result reached the screen.
                val confirmedEdit = target != null && appliedToStore is SessionWriteOutcome.Applied
                val shouldReload = confirmedEdit || outcome is SessionWriteOutcome.Applied
                if (shouldReload && isCurrentStoredPresetStore(model, token)) {
                    deviceSurfacePresenter.refresh()
                    reloadStoredPresets(model)
                }
                if (cleanupFailed) {
                    ModularStoredPresetFeedback.Failure(
                        name,
                        action,
                        SessionOperationError.LOCAL_STORAGE_UNAVAILABLE,
                    )
                } else {
                    ModularStoredPresetFeedback.Result(
                        name,
                        action,
                        SessionStoredPresetResult(outcome, 0, 0L),
                    )
                }
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (failure: Throwable) {
                if (target != null && failure is ModularServiceException.StoredPresetNotFound &&
                    attempt == presetFeedbackAttempt && isCurrentStoredPresetSession(model, token, generation)
                ) {
                    reloadStoredPresets(model)
                }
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
            failure.toSessionOperationError(),
        )

        is ModularSessionReplacedException -> ModularStoredPresetFeedback.Result(
            name,
            action,
            SessionStoredPresetResult(
                SessionWriteOutcome.Rejected(SessionRejection.STALE_SESSION),
                0,
                0L,
            ),
        )

        is ModularSessionNotOpenException -> ModularStoredPresetFeedback.Failure(
            name,
            action,
            SessionOperationError.NOT_OPEN,
        )

        else -> ModularStoredPresetFeedback.Failure(
            name,
            action,
            SessionOperationError.NOT_READY,
        )
    }

    fun setModularPeerAction(displayed: DeviceSessionState, peer: SessionPeer, action: SessionPeerAction) {
        if (displayed != modularScreenState.value?.sessionState || modularPhoneLinkBlocked()) return
        modularWriter.submitPeerAction(
            displayed,
            peer.id,
            action,
        ) { peerId, peerAction, snapshotRevision, sessionToken ->
            modularDeviceService.writePeer(
                peerId = peerId,
                action = peerAction.toBinding(),
                snapshotRevision = snapshotRevision,
                sessionToken = sessionToken,
            ).toSessionWriteOutcome()
        }
    }

    fun refreshPeers(displayed: DeviceSessionState) {
        if (displayed.view.connection !is SessionConnection.Ready) return
        modularWriter.submitPeerRefresh(displayed) { snapshotRevision, sessionToken ->
            modularDeviceService.refreshPeers(snapshotRevision, sessionToken).toSessionWriteOutcome()
        }
    }

    /**
     * Re-reads the remembered-source list for the automatic loop of the Sources screen.
     *
     * The read stays silent and is skipped while this writer is busy; the result tells the loop
     * whether it may keep polling.
     */
    suspend fun refreshPeersAutomatically(displayed: DeviceSessionState): Boolean {
        if (displayed.view.connection !is SessionConnection.Ready) return true
        return modularWriter.refreshPeersForLoop(displayed) { snapshotRevision, sessionToken ->
            modularDeviceService.refreshPeers(snapshotRevision, sessionToken).toSessionWriteOutcome()
        }
    }

    fun onDeviceUnpaired(macAddress: String) {
        if (sameModularTarget(macAddress, restoredRetry?.address)) restoredRetry = null
        val activeModularAddress = modularScreenState.value?.address
            ?: deviceServiceConnection.modularTargetAddressFlow.value
        if (modularSelectionState.value?.address.equals(macAddress, ignoreCase = true) ||
            activeModularAddress.equals(macAddress, ignoreCase = true)
        ) {
            stopDeviceService()
        }
        if (lastSelectedMacAddress.equals(macAddress, ignoreCase = true)) lastSelectedMacAddress = null
    }

    fun retryConnection(displayedMacAddress: String) {
        if (modularScreenState.value != null) return
        val address = lastSelectedMacAddress
        when {
            address == null -> retryRestoredDevice(displayedMacAddress)
            sameModularTarget(displayedMacAddress, address) -> selectDevice(address)
        }
    }

    private fun retryRestoredDevice(address: String) {
        val state = modularCoordinator.sessionState.value
        if (restoredRetry != null || state.view.connection !is SessionConnection.Closed ||
            state.savedTarget?.matches(address) == false
        ) {
            return
        }
        val request = RestoredRetry(address, state.sequence)
        restoredRetry = request
        viewModelScope.launch {
            try {
                val saved = savedDevices.list().firstOrNull { sameModularTarget(it.macAddress, request.address) }
                if (restoredRetry !== request ||
                    modularCoordinator.sessionState.value.sequence != request.sequence
                ) {
                    return@launch
                }
                if (saved != null) {
                    selectDevice(saved.macAddress)
                } else {
                    toastHandler.add(R.string.session_reason_device_not_found, Toast.LENGTH_SHORT)
                }
            } catch (_: SavedDevicesCatalogException) {
                if (restoredRetry === request &&
                    modularCoordinator.sessionState.value.sequence == request.sequence
                ) {
                    toastHandler.add(R.string.session_reason_connection_failed, Toast.LENGTH_SHORT)
                }
            } finally {
                if (restoredRetry === request) restoredRetry = null
            }
        }
    }

    internal fun retryModularConnection(displayed: ModularDeviceScreenState) {
        val state = displayed.sessionState
        if (displayed != modularScreenState.value || state.awaitingAudioProfile) return
        if (modularCoordinator.sessionState.value.sequence != state.sequence) return
        val view = state.view
        val connection = view.connection
        if (connection is SessionConnection.Reconnecting || connection is SessionConnection.ReadOnly ||
            (connection is SessionConnection.Ready && view.peerReadRequiresReconnect)
        ) {
            // These states still own a session or attempt. Retry starts fresh synchronization.
            modularCoordinator.requestSessionReopen(expectedRevision = state.sequence)
        } else {
            modularCoordinator.requestSessionOpen(expectedRevision = state.sequence)
        }
    }

    private fun handleServiceStartFailure(ex: Exception) {
        pendingSelectionAddress = null
        modularSelectionState.value = null
        modularWriter.resetForNewSelection()
        Log.e(TAG, "failed to start service: ${ex.javaClass.simpleName}")
        toastHandler.add(R.string.session_reason_connection_failed, Toast.LENGTH_SHORT)
    }

    private fun bindDeviceService() {
        if (isDeviceServiceBound) return
        try {
            isDeviceServiceBound = application.bindService(
                intentFactory(application, DeviceService::class.java),
                deviceServiceConnection,
                0,
            )
            if (!isDeviceServiceBound) pendingSelectionAddress = null
        } catch (ex: SecurityException) {
            pendingSelectionAddress = null
            Log.e(TAG, "failed to bind service", ex)
        }
    }

    private fun unbindDeviceService() {
        pendingSelectionAddress = null
        modularSelectionState.value = null
        modularWriter.resetForNewSelection()
        if (isDeviceServiceBound) {
            isDeviceServiceBound = false
            application.unbindService(deviceServiceConnection)
        }
        deviceServiceConnection.close()
    }

    override fun onCleared() {
        phoneLinkMonitor.stop()
        restoredRetry = null
        unbindDeviceService()
        super.onCleared()
    }

    fun stopDeviceService() {
        restoredRetry = null
        pendingSelectionAddress = null
        modularSelectionState.value = null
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
