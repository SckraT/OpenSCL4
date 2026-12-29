@file:OptIn(ExperimentalSharedTransitionApi::class)

package com.oppzippy.openscq30.ui

import androidx.activity.compose.PredictiveBackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.ExperimentalSharedTransitionApi
import androidx.compose.animation.SharedTransitionLayout
import androidx.compose.animation.core.SeekableTransitionState
import androidx.compose.animation.core.rememberTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.hilt.lifecycle.viewmodel.compose.hiltViewModel
import com.oppzippy.openscq30.R
import com.oppzippy.openscq30.features.battery.SystemBatteryMode
import com.oppzippy.openscq30.features.battery.SystemBatteryViewModel
import com.oppzippy.openscq30.features.battery.batteryShape
import com.oppzippy.openscq30.features.battery.rememberSystemBatteryPercent
import com.oppzippy.openscq30.features.battery.systemBatteryApplies
import com.oppzippy.openscq30.features.battery.systemBatteryTwsApplies
import com.oppzippy.openscq30.features.battery.useSystemBattery
import com.oppzippy.openscq30.features.modular.ModularPilotConnection
import com.oppzippy.openscq30.features.modular.snapshot
import com.oppzippy.openscq30.features.modular.summaryRes
import com.oppzippy.openscq30.features.modular.toDeviceSettingsContent
import com.oppzippy.openscq30.features.preferences.DeviceUiPreferencesViewModel
import com.oppzippy.openscq30.features.preferences.prefersDarkTheme
import com.oppzippy.openscq30.features.preferences.prefersDynamicColor
import com.oppzippy.openscq30.ui.deviceselection.ActiveDevice
import com.oppzippy.openscq30.ui.deviceselection.ActiveDeviceState
import com.oppzippy.openscq30.ui.deviceselection.AppControl
import com.oppzippy.openscq30.ui.deviceselection.AppControlSnapshot
import com.oppzippy.openscq30.ui.deviceselection.DeviceNavigationState
import com.oppzippy.openscq30.ui.deviceselection.DeviceSelectionScreen
import com.oppzippy.openscq30.ui.deviceselection.modularListActiveDevice
import com.oppzippy.openscq30.ui.deviceselection.modularListSettings
import com.oppzippy.openscq30.ui.deviceselection.systemBattery
import com.oppzippy.openscq30.ui.deviceselection.toAppControlSnapshot
import com.oppzippy.openscq30.ui.devicesettings.ModularDeviceSettingsScreen
import com.oppzippy.openscq30.ui.settings.soundModesViewApplies
import com.oppzippy.openscq30.ui.sound.SoundConnectionStateScreen
import com.oppzippy.openscq30.ui.theme.OpenSCQ30Theme
import com.oppzippy.openscq30.ui.utils.LocalRootAnimatedVisibilityScope
import com.oppzippy.openscq30.ui.utils.LocalSharedTransitionScope
import kotlin.coroutines.cancellation.CancellationException

@Composable
fun OpenSCQ30Root(
    viewModel: OpenSCQ30RootViewModel = hiltViewModel(),
    uiPreferences: DeviceUiPreferencesViewModel = hiltViewModel(),
    systemBattery: SystemBatteryViewModel = hiltViewModel(),
) {
    viewModel.toastHandler.Show()
    OpenSCQ30Theme(darkTheme = prefersDarkTheme(), dynamicColor = prefersDynamicColor()) {
        Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
            val connectingAddress by viewModel.connectingAddress.collectAsState()
            val modularScreen by viewModel.modularScreenState.collectAsState()
            val phoneLinkBlocked by viewModel.phoneLinkBlockedState.collectAsState()
            val phoneLinkSyncing by viewModel.phoneLinkSyncingState.collectAsState()
            val modularListSession by viewModel.modularListSessionState.collectAsState()
            val showOneEarbudBadge by uiPreferences.oneEarbudBadgeFlow.collectAsState()
            val systemBatteryMode by uiPreferences.systemBatteryModeFlow.collectAsState()
            var navigation by rememberSaveable(stateSaver = deviceNavigationSaver) {
                mutableStateOf(DeviceNavigationState())
            }
            val requestedMacAddress = navigation.requestedMacAddress
            val waitingDevice = connectingAddress?.let { ActiveDevice(it, ActiveDeviceState.Connecting) }
            val appControl = waitingDevice?.toAppControlSnapshot()
                ?: modularScreen?.toAppControlSnapshot(requestedMacAddress)
                ?: AppControlSnapshot()
            LaunchedEffect(appControl) {
                navigation = navigation.onAppControl(appControl)
            }
            val showDevice = navigation.showDevice
            val modularSnapshot = modularScreen?.pilotState?.snapshot()
            val modularContent = remember(modularSnapshot) { modularSnapshot?.toDeviceSettingsContent() }

            val activeSettings = remember(modularContent) { modularContent?.settings.orEmpty().toMap() }
            val activeShape = remember(activeSettings) { batteryShape(activeSettings) }
            val modesViewApplies = remember(modularContent, activeSettings) {
                soundModesViewApplies(modularContent?.deviceModel, activeSettings)
            }

            // My devices and the device screen: the device card turns into the card on top of the overview and back.
            // A back swipe moves the change along with the finger.
            val screenTransition = remember { SeekableTransitionState(showDevice) }
            LaunchedEffect(showDevice) {
                if (screenTransition.currentState != showDevice || screenTransition.targetState != showDevice) {
                    screenTransition.animateTo(showDevice)
                }
            }
            // Nested NavHosts register their Back handlers after this one and handle their own pages first.
            PredictiveBackHandler(enabled = showDevice) { progress ->
                try {
                    progress.collect { event -> screenTransition.seekTo(event.progress, targetState = false) }
                    navigation = navigation.showList()
                } catch (cancelled: CancellationException) {
                    screenTransition.animateTo(true)
                    throw cancelled
                }
            }
            val transition = rememberTransition(screenTransition, label = "device screen")
            SharedTransitionLayout {
                CompositionLocalProvider(LocalSharedTransitionScope provides this) {
                    transition.AnimatedContent(
                        transitionSpec = { fadeIn(tween(300, delayMillis = 60)) togetherWith fadeOut(tween(220)) },
                    ) { deviceShown ->
                        CompositionLocalProvider(LocalRootAnimatedVisibilityScope provides this) {
                            if (deviceShown) {
                                DeviceScreen(
                                    viewModel = viewModel,
                                    connectingAddress = connectingAddress,
                                    modularScreen = modularScreen,
                                    requestedMacAddress = requestedMacAddress,
                                    phoneLinkBlocked = phoneLinkBlocked,
                                    phoneLinkSyncing = phoneLinkSyncing,
                                    preferences = uiPreferences,
                                    systemBattery = systemBattery,
                                    onShowDeviceList = { navigation = navigation.showList() },
                                    onDisconnected = { navigation = navigation.clearDevice() },
                                )
                            } else {
                                val modular = modularListSession
                                val activeDevice = waitingDevice ?: modular?.let {
                                    val address = modular.address ?: requestedMacAddress
                                    phoneLinkGatedActiveDevice(
                                        address = address,
                                        phoneLinkBlocked = phoneLinkBlocked,
                                        phoneLinkSyncing = phoneLinkSyncing,
                                        connected = activeDeviceForModular(
                                            session = modular,
                                            requestedMacAddress = requestedMacAddress,
                                            showOneEarbudBadge = showOneEarbudBadge,
                                            systemBatteryMode = systemBatteryMode,
                                            systemBattery = systemBattery,
                                        ),
                                    )
                                }
                                DeviceSelectionScreen(
                                    activeDevice = activeDevice,
                                    soundModesViewApplies = modesViewApplies,
                                    systemBatteryApplies = systemBatteryApplies(activeShape),
                                    systemBatteryTwsApplies = systemBatteryTwsApplies(activeShape),
                                    onDeviceSelected = {
                                        navigation = navigation.openDevice(it.macAddress)
                                        viewModel.selectDevice(it.macAddress)
                                    },
                                    onDeviceConnectRequested = {
                                        // Keep the list visible until the app actually controls the device.
                                        navigation = navigation.requestControl(it.macAddress)
                                        viewModel.selectDevice(it.macAddress)
                                    },
                                    onDeviceUnpaired = {
                                        viewModel.onDeviceUnpaired(it.macAddress)
                                        navigation = navigation.forgetDevice(it.macAddress)
                                    },
                                )
                            }
                        }
                    }
                }
            }
            if (viewModel.version2BreakingChangesMessage.shouldShow.collectAsState(false).value) {
                WhatsNew(
                    messageHtml = stringResource(R.string.version_2_breaking_changes),
                    onClose = { viewModel.version2BreakingChangesMessage.setShown() },
                )
            }
        }
    }
}

private val deviceNavigationSaver = listSaver<DeviceNavigationState, Any?>(
    save = { listOf(it.showDeviceList, it.requestedMacAddress, it.listConnectMacAddress) },
    restore = { DeviceNavigationState(it[0] as Boolean, it[1] as String?, it[2] as String?) },
)

@Composable
internal fun DeviceScreen(
    viewModel: OpenSCQ30RootViewModel,
    connectingAddress: String? = null,
    modularScreen: ModularDeviceScreenState?,
    requestedMacAddress: String?,
    phoneLinkBlocked: Boolean = false,
    phoneLinkSyncing: Boolean = false,
    preferences: DeviceUiPreferencesViewModel,
    systemBattery: SystemBatteryViewModel,
    onShowDeviceList: () -> Unit,
    onDisconnected: () -> Unit,
) {
    val modularPendingWrites by viewModel.modularPendingWrites.collectAsState()
    val modularWriteFeedback by viewModel.modularWriteFeedback.collectAsState()
    val modularStoredPresets by viewModel.modularStoredPresets.collectAsState()
    // The action is built from the list this composition displays: a callback of an older card keeps the
    // identity of that card instead of reading the state as it is when the click arrives.
    val displayedStoredPresets = modularStoredPresets
    val modularLegacyProfiles by viewModel.modularLegacyEqualizerProfiles.collectAsState()
    val modularFeaturedSettingSlots by viewModel.modularFeaturedSettingSlots.collectAsState()
    val modularQuickPresetSlots by viewModel.modularQuickPresetSlots.collectAsState()
    val disconnect = {
        viewModel.stopDeviceService()
        onDisconnected()
        onShowDeviceList()
    }
    if (modularScreen != null && (
            requestedMacAddress == null || modularScreen.address == null ||
                requestedMacAddress.equals(modularScreen.address, ignoreCase = true)
            )
    ) {
        // Same-target reconnects replace the session token and generation but keep the displayed page;
        // only switching to another device resets the screen state.
        key(modularScreen.address) {
            ModularDeviceSettingsScreen(
                pilotState = modularScreen.pilotState,
                macAddress = modularScreen.address ?: requestedMacAddress,
                phoneLinkBlocked = phoneLinkBlocked,
                phoneLinkSyncing = phoneLinkSyncing,
                preferences = preferences,
                systemBattery = systemBattery,
                pendingWrites = modularPendingWrites,
                writeFeedback = modularWriteFeedback,
                onBack = onShowDeviceList,
                onRetry = { viewModel.retryModularConnection(modularScreen) },
                onDisconnect = disconnect,
                setSettingValues = { viewModel.setModularSettingValues(modularScreen, it) },
                setLiveEqualizer = { viewModel.setModularLiveEqualizer(modularScreen, it) },
                storedPresets = modularStoredPresets.presets,
                storedPresetFailure = modularStoredPresets.failure,
                lastAppliedStoredPreset = modularStoredPresets.lastApplied,
                storedPresetFeedback = modularStoredPresets.feedback,
                onApplyStoredPreset = displayedStoredPresets.storedPresetApplyAction(
                    viewModel::applyModularStoredPreset,
                ),
                onSaveStoredPreset = { viewModel.saveModularStoredPreset(it) },
                onToggleStoredPresetField = { preset, settingId, enabled ->
                    displayedStoredPresets.storedPresetTarget(preset)?.let { target ->
                        viewModel.toggleModularStoredPresetField(target, settingId, enabled)
                    }
                },
                onDeleteStoredPreset = { preset ->
                    displayedStoredPresets.storedPresetTarget(preset)?.let(viewModel::deleteModularStoredPreset)
                },
                onDismissStoredPresetFeedback = {
                    displayedStoredPresets.feedbackAttempt?.let(viewModel::dismissModularPresetFeedback)
                },
                legacyEqualizerProfiles = modularLegacyProfiles,
                onPeerAction = { displayed, peer, action ->
                    viewModel.setModularPeerAction(displayed, peer, action)
                },
                onRefreshPeers = { displayed -> viewModel.refreshModularPeers(displayed) },
                onAutomaticRefreshPeers = { displayed -> viewModel.refreshModularPeersAutomatically(displayed) },
                onNotificationPermissionGranted = viewModel::refreshNotification,
                featuredSettingSlots = modularFeaturedSettingSlots,
                quickPresetSlots = modularQuickPresetSlots,
                onFeaturedSettingSlotChange = viewModel::setModularFeaturedSettingSlot,
                onQuickPresetSlotChange = viewModel::setModularQuickPresetSlot,
            )
        }
    } else {
        SoundConnectionStateScreen(
            connecting = connectingAddress != null,
            onBack = onShowDeviceList,
            onRetry = { requestedMacAddress?.let(viewModel::retryConnection) },
        )
    }
}

@Composable
private fun activeDeviceForModular(
    session: ModularDeviceScreenState,
    requestedMacAddress: String?,
    showOneEarbudBadge: Boolean,
    systemBatteryMode: SystemBatteryMode,
    systemBattery: SystemBatteryViewModel,
): ActiveDevice? {
    val address = session.address ?: requestedMacAddress
    val activeDevice = modularListActiveDevice(address, session.pilotState, showOneEarbudBadge) ?: return null
    val hasCurrentValues = activeDevice.state == ActiveDeviceState.Connected ||
        (activeDevice.state == ActiveDeviceState.ReadOnly && session.pilotState.snapshot() != null)
    if (!hasCurrentValues) return activeDevice
    val settings = remember(session.pilotState) { session.pilotState.modularListSettings() }
    val shape = remember(settings) { batteryShape(settings) }
    val systemPercent = rememberSystemBatteryPercent(
        activeDevice.macAddress,
        systemBatteryMode,
        systemBattery,
    )
    val systemReading = systemPercent?.takeIf { useSystemBattery(systemBatteryMode, shape, it) }
    return if (systemReading != null) {
        activeDevice.copy(batteries = systemBattery(systemReading, shape.isTws))
    } else {
        activeDevice
    }
}

internal fun ModularDeviceScreenState.toAppControlSnapshot(fallbackMacAddress: String?): AppControlSnapshot {
    val address = this.address ?: fallbackMacAddress
    return when (val connection = pilotState.view.connection) {
        is ModularPilotConnection.Connecting,
        is ModularPilotConnection.Reconnecting,
        -> AppControlSnapshot(address, AppControl.Connecting)

        is ModularPilotConnection.Closed -> AppControlSnapshot()

        is ModularPilotConnection.Failed -> AppControlSnapshot(
            address,
            AppControl.Controlling,
            failureSummaryRes = connection.failure.summaryRes(),
        )

        else -> AppControlSnapshot(address, AppControl.Controlling)
    }
}
