@file:OptIn(ExperimentalMaterial3Api::class)

package com.oppzippy.openscq30.ui.devicesettings

import android.net.Uri
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredWidth
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.hilt.lifecycle.viewmodel.compose.hiltViewModel
import androidx.navigation.NavType
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.compose.currentBackStackEntryAsState
import androidx.navigation.compose.rememberNavController
import androidx.navigation.navArgument
import com.oppzippy.openscq30.R
import com.oppzippy.openscq30.features.battery.SystemBatteryViewModel
import com.oppzippy.openscq30.features.battery.batteryShape
import com.oppzippy.openscq30.features.battery.systemBatteryApplies
import com.oppzippy.openscq30.features.battery.systemBatteryTwsApplies
import com.oppzippy.openscq30.features.equalizer.storage.LegacyEqualizerProfile
import com.oppzippy.openscq30.features.modular.ModularPilotCommandFailure
import com.oppzippy.openscq30.features.modular.ModularPilotConnection
import com.oppzippy.openscq30.features.modular.ModularPilotFailure
import com.oppzippy.openscq30.features.modular.ModularPilotIoStage
import com.oppzippy.openscq30.features.modular.ModularPilotPeer
import com.oppzippy.openscq30.features.modular.ModularPilotPeerAction
import com.oppzippy.openscq30.features.modular.ModularPilotPresetStopReason
import com.oppzippy.openscq30.features.modular.ModularPilotProfileStoreFailure
import com.oppzippy.openscq30.features.modular.ModularPilotReadOnlyReason
import com.oppzippy.openscq30.features.modular.ModularPilotState
import com.oppzippy.openscq30.features.modular.ModularPilotStoredPresetResult
import com.oppzippy.openscq30.features.modular.ModularPilotWriteOutcome
import com.oppzippy.openscq30.features.modular.ModularSessionToken
import com.oppzippy.openscq30.features.modular.ModularSettingWriteFeedback
import com.oppzippy.openscq30.features.modular.StoredQuickPresetFailure
import com.oppzippy.openscq30.features.modular.confirmedSnapshot
import com.oppzippy.openscq30.features.modular.formatGainTenths
import com.oppzippy.openscq30.features.modular.summaryRes
import com.oppzippy.openscq30.features.modular.toDeviceSettingsContent
import com.oppzippy.openscq30.features.modular.withoutPhoneLinkDependentValues
import com.oppzippy.openscq30.features.preferences.DeviceUiPreferencesViewModel
import com.oppzippy.openscq30.lib.wrapper.QuickPreset
import com.oppzippy.openscq30.lib.wrapper.Value
import com.oppzippy.openscq30.ui.ModularStoredPresetAction
import com.oppzippy.openscq30.ui.ModularStoredPresetFeedback
import com.oppzippy.openscq30.ui.PendingSettingWrite
import com.oppzippy.openscq30.ui.applyStoredQuickPresetByName
import com.oppzippy.openscq30.ui.devicesettings.screens.StatusNotificationScreen
import com.oppzippy.openscq30.ui.settings.SettingsPage
import com.oppzippy.openscq30.ui.settings.soundModesViewApplies
import com.oppzippy.openscq30.ui.showPhoneLinkBanner
import com.oppzippy.openscq30.ui.sound.BOTH_EARBUDS_SETTING_IDS
import com.oppzippy.openscq30.ui.sound.LocalPendingSettingWrites
import com.oppzippy.openscq30.ui.sound.LocalSettingAvailability
import com.oppzippy.openscq30.ui.sound.LocalSettingControls
import com.oppzippy.openscq30.ui.sound.LocalSettingsReadOnly
import com.oppzippy.openscq30.ui.sound.ModularEqualizerPage
import com.oppzippy.openscq30.ui.sound.ModularProfilesPage
import com.oppzippy.openscq30.ui.sound.OverviewBlock
import com.oppzippy.openscq30.ui.sound.OverviewLayoutEditor
import com.oppzippy.openscq30.ui.sound.SettingGroup
import com.oppzippy.openscq30.ui.sound.SoundCasePage
import com.oppzippy.openscq30.ui.sound.SoundComfortPage
import com.oppzippy.openscq30.ui.sound.SoundConnectionsPage
import com.oppzippy.openscq30.ui.sound.SoundControlsPage
import com.oppzippy.openscq30.ui.sound.SoundDashboardLink
import com.oppzippy.openscq30.ui.sound.SoundEffectsPage
import com.oppzippy.openscq30.ui.sound.SoundModesPage
import com.oppzippy.openscq30.ui.sound.SoundOneEarbudNotice
import com.oppzippy.openscq30.ui.sound.SoundOverview
import com.oppzippy.openscq30.ui.sound.SoundPowerPage
import com.oppzippy.openscq30.ui.sound.SoundPresetEditorPage
import com.oppzippy.openscq30.ui.sound.SoundPresetsPage
import com.oppzippy.openscq30.ui.sound.SoundSettingsListPage
import com.oppzippy.openscq30.ui.sound.groupSettings
import com.oppzippy.openscq30.ui.sound.isOnlyOneEarbudConnected
import com.oppzippy.openscq30.ui.sound.isTws
import com.oppzippy.openscq30.ui.sound.title
import com.oppzippy.openscq30.ui.utils.NavTransitions
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.update

private const val MODULAR_HOME = "overview"
private const val MODULAR_SOUND = "sound"
private const val MODULAR_EQUALIZER = "equalizer"
private const val MODULAR_CONTROLS = "controls"
private const val MODULAR_COMFORT = "comfort"
private const val MODULAR_CONNECTIONS = "connections"
private const val MODULAR_CASE = "case"
private const val MODULAR_SPATIAL = "spatial"
private const val MODULAR_POWER = "power"
private const val MODULAR_ALL_SETTINGS = "allSettings"
private const val MODULAR_APP_SETTINGS = "appSettings"
private const val MODULAR_NOTIFICATIONS = "notifications"
private const val MODULAR_OVERVIEW_LAYOUT = "overviewLayout"
private const val MODULAR_GROUP = "group/{id}"
private const val MODULAR_PRESETS = "presets"
private const val MODULAR_PRESET_EDITOR = "preset/{name}"
private const val MODULAR_PROFILES = "profiles"

/**
 * Interval between automatic re-reads of the remembered multipoint sources while the Sources screen
 * stays visible.
 *
 * The session publishes no event for a source joining or leaving the multipoint session: while the
 * connection is ready it ignores unsolicited frames, and the peer list (`0B 01`) is read only on
 * connection startup, after a confirmed multipoint toggle, around peer actions and on an explicit
 * refresh. A source that connects while this screen stays open is therefore only observable by asking
 * the session to re-read the list again. The loop awaits every read, so reads never overlap; the
 * interval only spaces them, and it stays longer than the session's five-second multi-response
 * deadline so one unanswered read cannot fill the whole session on every tick.
 */
internal const val MODULAR_PEER_REFRESH_INTERVAL_MS: Long = 6_000L

/**
 * Identity and cadence of the automatic peer-list refresh loop of the Sources screen.
 *
 * The displayed revision is deliberately not part of this key. Every confirmed read, including one
 * that returns the same list, publishes a new revision, so a revision-keyed effect would restart
 * itself and refresh again without waiting for [intervalMillis]. Only a new session token restarts the
 * loop.
 */
internal data class ModularPeerRefreshLoop(val intervalMillis: Long, val sessionToken: ModularSessionToken)

/**
 * Resolves the automatic peer-list refresh loop for the displayed state, or null when it must not run.
 *
 * The loop runs only while the Sources route is open, the displayed connection is writable, the
 * confirmed snapshot publishes a source list, a session owns the displayed state and source reads
 * are safe on its connection. Leaving the screen or losing any of these conditions cancels the loop.
 */
internal fun modularPeerRefreshLoop(
    onSourcesRoute: Boolean,
    readOnly: Boolean,
    peersAvailable: Boolean,
    sessionToken: ModularSessionToken?,
    peerReadRequiresReconnect: Boolean = false,
): ModularPeerRefreshLoop? {
    if (!onSourcesRoute || readOnly || !peersAvailable || sessionToken == null || peerReadRequiresReconnect) return null
    return ModularPeerRefreshLoop(MODULAR_PEER_REFRESH_INTERVAL_MS, sessionToken)
}

/**
 * Runs the automatic peer-list refresh loop of the Sources screen.
 *
 * Every tick awaits its read, so two reads never overlap. A tick is skipped while a write owns the
 * session, and an unsuccessful read stops the polling until the user asks for a refresh: a device
 * that answers the state read but not the source list must not occupy the session on every
 * interval. A read that expires in the session queue behind another command is such an
 * unsuccessful read. [refresh] returns whether the loop may keep polling.
 */
internal suspend fun modularPeerRefreshLoopBody(
    intervalMillis: Long,
    isBusy: () -> Boolean,
    refresh: suspend () -> Boolean,
    waitInterval: suspend (Long) -> Unit,
    awaitResume: suspend () -> Unit,
) {
    while (true) {
        if (!isBusy() && !refresh()) {
            awaitResume()
        }
        waitInterval(intervalMillis)
    }
}

/**
 * Waits for a manual refresh pressed after [since].
 *
 * [since] is the counter value the parked read started from, so a refresh the user pressed while
 * that read was still in flight is not lost: the loop resumes at once instead of waiting for
 * another press.
 */
internal suspend fun awaitManualRefresh(manualRefreshes: StateFlow<Long>, since: Long) {
    if (manualRefreshes.value > since) return
    manualRefreshes.first { it > since }
}

/**
 * The standard device screen in the closed mode, driven by the service's shared modular state.
 *
 * It keeps the existing device card, overview and setting editors. The catalog of the displayed confirmed
 * revision decides which rows exist and how they are grouped, typed and made available; there is no model
 * table in Kotlin. Every draft value is bound to the displayed revision, and only the service's typed result
 * is shown as feedback. The confirmed snapshot stays the one the service published.
 */
@Composable
fun ModularDeviceSettingsScreen(
    pilotState: ModularPilotState,
    phoneLinkBlocked: Boolean = false,
    phoneLinkSyncing: Boolean = false,
    pendingWrites: Map<String, PendingSettingWrite>,
    writeFeedback: ModularSettingWriteFeedback?,
    onBack: () -> Unit,
    onRetry: () -> Unit,
    onDisconnect: () -> Unit,
    setSettingValues: (List<Pair<String, Value>>) -> Unit,
    setLiveEqualizer: (List<Short>) -> Unit = {},
    storedPresets: List<QuickPreset> = emptyList(),
    storedPresetFailure: StoredQuickPresetFailure? = null,
    lastAppliedStoredPreset: String? = null,
    storedPresetFeedback: ModularStoredPresetFeedback? = null,
    onApplyStoredQuickPreset: (QuickPreset) -> Unit = {},
    onSaveQuickPreset: (String) -> Unit = {},
    onSetQuickPresetFieldEnabled: (QuickPreset, String, Boolean) -> Unit = { _, _, _ -> },
    onDeleteQuickPreset: (QuickPreset) -> Unit = {},
    onDismissStoredPresetFeedback: () -> Unit = {},
    legacyEqualizerProfiles: List<LegacyEqualizerProfile> = emptyList(),
    onPeerAction: (ModularPilotState, ModularPilotPeer, ModularPilotPeerAction) -> Unit = { _, _, _ -> },
    onRefreshPeers: (ModularPilotState) -> Unit = {},
    /**
     * Re-reads the source list for the automatic loop of the Sources screen and reports whether the
     * loop may keep polling. The manual [onRefreshPeers] stays the only path that shows a typed result.
     */
    onAutomaticRefreshPeers: suspend (ModularPilotState) -> Boolean = { true },
    onNotificationPermissionGranted: () -> Unit = {},
    featuredSettingSlots: List<String?> = emptyList(),
    quickPresetSlots: List<String?> = emptyList(),
    onFeaturedSettingSlotChange: (Int, String?) -> Unit = { _, _ -> },
    onQuickPresetSlotChange: (Int, String?) -> Unit = { _, _ -> },
    /**
     * The saved target's address, or the navigation's requested address when the session has no saved
     * target, used only to look Android's own battery percentage up for the overview. It stays out of
     * the snapshot, the logs and the notifications.
     */
    macAddress: String? = null,
    preferences: DeviceUiPreferencesViewModel = hiltViewModel(),
    systemBattery: SystemBatteryViewModel = hiltViewModel(),
) {
    val connection = pilotState.view.connection
    val snapshot = connection.confirmedSnapshot()
    if (snapshot == null) {
        ModularConnectionStateScreen(connection, pilotState.awaitingAudioProfile, onBack, onRetry)
        return
    }
    // The action carries the record this composition displayed: the identity is resolved from the list
    // the cards were built from, and the view model never looks a revision up by name again.
    val applyStoredQuickPreset: (String) -> Unit =
        storedPresets.applyStoredQuickPresetByName(onApplyStoredQuickPreset)
    val rawContent = remember(snapshot) { snapshot.toDeviceSettingsContent() }
    val content = remember(rawContent, phoneLinkBlocked) {
        if (phoneLinkBlocked) rawContent.withoutPhoneLinkDependentValues() else rawContent
    }
    // Label memory lives at screen level so fallback ordinals survive leaving and re-entering a page.
    val sourceLabelMemory = remember { ModularSourceLabelMemory() }
    val byCategory = content.byCategory
    val settings = content.settings
    val settingsById = remember(settings) { settings.toMap() }
    val grouped = remember(byCategory) { groupSettings(byCategory) }
    fun groupSettingsOf(group: SettingGroup) = grouped[group].orEmpty()
    val modeSettings = groupSettingsOf(SettingGroup.SoundModes)
    val equalizerSettings = groupSettingsOf(SettingGroup.Equalizer)
    val controlSettings = groupSettingsOf(SettingGroup.Controls)
    val comfortSettings = groupSettingsOf(SettingGroup.Comfort)
    val connectionSettings = groupSettingsOf(SettingGroup.Connections)
    val caseSettings = groupSettingsOf(SettingGroup.Case)
    val effectSettings = groupSettingsOf(SettingGroup.SoundEffects)
    val powerSettings = groupSettingsOf(SettingGroup.Power)
    val oneEarbudOnly = remember(settingsById) { isOnlyOneEarbudConnected(settingsById) }
    val activeBatteryShape = remember(settingsById) { batteryShape(settingsById) }
    val availableBlocks = remember(grouped, byCategory, settings) {
        buildSet {
            if (modeSettings.isNotEmpty()) add(OverviewBlock.SoundMode)
            if ("equalizer" in byCategory || settings.any { it.first in BOTH_EARBUDS_SETTING_IDS }) {
                add(OverviewBlock.Equalizer)
            }
            add(OverviewBlock.QuickPresets)
            if (controlSettings.isNotEmpty()) add(OverviewBlock.Controls)
            if (comfortSettings.isNotEmpty()) add(OverviewBlock.Comfort)
            if (effectSettings.isNotEmpty()) add(OverviewBlock.Spatial)
            if (powerSettings.isNotEmpty()) add(OverviewBlock.Power)
            if (connectionSettings.isNotEmpty()) add(OverviewBlock.Connections)
            if (caseSettings.isNotEmpty()) add(OverviewBlock.Case)
        }
    }

    val navController = rememberNavController()
    val entry by navController.currentBackStackEntryAsState()
    val route = entry?.destination?.route ?: MODULAR_HOME
    val rootRoute = route in setOf(MODULAR_HOME, MODULAR_APP_SETTINGS)
    val selectedGroup = entry?.arguments?.getString("id")
        ?.let { id -> SettingGroup.entries.firstOrNull { it.id == id } }
    val readOnly = connection !is ModularPilotConnection.Ready || phoneLinkBlocked
    val peersAvailable = content.peers != null
    val peerReadRequiresReconnect = pilotState.view.peerReadRequiresReconnect
    val peerRefreshLoop = modularPeerRefreshLoop(
        onSourcesRoute = route == MODULAR_CONNECTIONS,
        readOnly = readOnly,
        peersAvailable = peersAvailable,
        sessionToken = pilotState.sessionToken,
        peerReadRequiresReconnect = peerReadRequiresReconnect,
    )
    val latestPilotState by rememberUpdatedState(pilotState)
    val latestPendingWrites by rememberUpdatedState(pendingWrites)
    val currentAutomaticRefresh by rememberUpdatedState(onAutomaticRefreshPeers)
    val manualRefreshes = remember { MutableStateFlow(0L) }
    var automaticReadStartedAt by remember { mutableStateOf(0L) }
    LaunchedEffect(peerRefreshLoop, pilotState.view.generation) {
        val interval = peerRefreshLoop?.intervalMillis ?: return@LaunchedEffect
        modularPeerRefreshLoopBody(
            intervalMillis = interval,
            isBusy = { latestPendingWrites.isNotEmpty() },
            // Each tick submits the latest displayed state: a refresh publishes a new revision, so
            // the next read must bind to that revision instead of the one captured at screen entry.
            refresh = {
                automaticReadStartedAt = manualRefreshes.value
                currentAutomaticRefresh(latestPilotState)
            },
            waitInterval = { delay(it) },
            awaitResume = { awaitManualRefresh(manualRefreshes, automaticReadStartedAt) },
        )
    }
    val writeIfWritable: (List<Pair<String, Value>>) -> Unit = { values ->
        if (!readOnly && pendingWrites.isEmpty()) setSettingValues(values)
    }
    val lost = connection as? ModularPilotConnection.Failed
    val readOnlyConnection = connection as? ModularPilotConnection.ReadOnly
    val fontScale = LocalDensity.current.fontScale
    var showMenu by remember { mutableStateOf(false) }
    var confirmDisconnect by remember { mutableStateOf(false) }

    fun groupRoute(group: SettingGroup): String = when (group) {
        SettingGroup.SoundModes -> MODULAR_SOUND
        SettingGroup.Equalizer -> MODULAR_EQUALIZER
        SettingGroup.SoundEffects -> MODULAR_SPATIAL
        SettingGroup.Controls -> MODULAR_CONTROLS
        SettingGroup.Comfort -> MODULAR_COMFORT
        SettingGroup.Power -> MODULAR_POWER
        SettingGroup.Connections -> MODULAR_CONNECTIONS
        SettingGroup.Case -> MODULAR_CASE
        else -> "group/${group.id}"
    }

    if (confirmDisconnect) {
        AlertDialog(
            onDismissRequest = { confirmDisconnect = false },
            title = { Text(stringResource(R.string.sound_overview_disconnect_confirm)) },
            text = { Text(stringResource(R.string.sound_overview_disconnect_hint)) },
            confirmButton = {
                TextButton(onClick = {
                    confirmDisconnect = false
                    onDisconnect()
                }) { Text(stringResource(R.string.disconnect)) }
            },
            dismissButton = {
                TextButton(onClick = { confirmDisconnect = false }) { Text(stringResource(R.string.cancel)) }
            },
        )
    }

    val title = when (route) {
        MODULAR_HOME -> stringResource(R.string.app_name)
        MODULAR_SOUND -> stringResource(R.string.sound_overview_sound_mode)
        MODULAR_EQUALIZER -> stringResource(R.string.equalizer)
        MODULAR_CONTROLS -> stringResource(R.string.sound_overview_controls)
        MODULAR_COMFORT -> stringResource(R.string.sound_overview_comfort)
        MODULAR_CONNECTIONS -> stringResource(R.string.sound_overview_connections)
        MODULAR_CASE -> stringResource(R.string.sound_overview_case)
        MODULAR_SPATIAL -> stringResource(R.string.sound_overview_effects)
        MODULAR_POWER -> stringResource(R.string.sound_overview_power)
        MODULAR_APP_SETTINGS -> stringResource(R.string.settings)
        MODULAR_OVERVIEW_LAYOUT -> stringResource(R.string.sound_overview_edit)
        MODULAR_PRESETS, MODULAR_PRESET_EDITOR -> stringResource(R.string.quick_presets)
        MODULAR_PROFILES -> stringResource(R.string.sound_profile_saved_profiles)
        MODULAR_GROUP -> selectedGroup?.title().orEmpty()
        else -> stringResource(R.string.sound_overview_all_settings)
    }

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(title, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                navigationIcon = {
                    if (!rootRoute) {
                        IconButton(onClick = { navController.popBackStack() }) {
                            Icon(painterResource(R.drawable.arrow_back_24px), stringResource(R.string.back))
                        }
                    }
                },
                actions = {
                    if (route == MODULAR_HOME) {
                        IconButton(onClick = onBack) {
                            Icon(
                                painterResource(R.drawable.earbuds_2_24px),
                                stringResource(R.string.sound_overview_devices),
                            )
                        }
                    }
                    IconButton(onClick = { showMenu = true }) {
                        Icon(
                            painterResource(R.drawable.sound_more),
                            stringResource(R.string.sound_overview_device_actions),
                        )
                    }
                    DropdownMenu(expanded = showMenu, onDismissRequest = { showMenu = false }) {
                        if (route != MODULAR_HOME) {
                            DropdownMenuItem(
                                text = { Text(stringResource(R.string.sound_overview_devices)) },
                                onClick = {
                                    showMenu = false
                                    onBack()
                                },
                            )
                        }
                        if (route != MODULAR_ALL_SETTINGS) {
                            DropdownMenuItem(text = {
                                Text(stringResource(R.string.sound_overview_all_settings))
                            }, onClick = {
                                showMenu = false
                                navController.navigate(MODULAR_ALL_SETTINGS)
                            })
                        }
                        if (route == MODULAR_HOME) {
                            DropdownMenuItem(text = { Text(stringResource(R.string.sound_overview_edit)) }, onClick = {
                                showMenu = false
                                navController.navigate(MODULAR_OVERVIEW_LAYOUT)
                            })
                        }
                        DropdownMenuItem(text = {
                            Text(stringResource(R.string.quick_presets))
                        }, onClick = {
                            showMenu = false
                            navController.navigate(MODULAR_PRESETS)
                        })
                        DropdownMenuItem(text = {
                            Text(stringResource(R.string.sound_profile_saved_profiles))
                        }, onClick = {
                            showMenu = false
                            navController.navigate(MODULAR_PROFILES)
                        })
                        DropdownMenuItem(text = {
                            Text(stringResource(R.string.sound_overview_disconnect))
                        }, onClick = {
                            showMenu = false
                            confirmDisconnect = true
                        })
                    }
                },
            )
        },
        bottomBar = {
            if (rootRoute) {
                BoxWithConstraints {
                    val labelWidth = (maxWidth / 2).coerceAtLeast(48.dp)
                    NavigationBar {
                        listOf(
                            Triple(MODULAR_HOME, R.string.sound_overview_device, R.drawable.earbuds_2_24px),
                            Triple(MODULAR_APP_SETTINGS, R.string.settings, R.drawable.settings_24px),
                        ).forEach { (destination, label, icon) ->
                            NavigationBarItem(
                                modifier = Modifier.heightIn(
                                    min = (80 + 48 * (fontScale - 1).coerceAtLeast(0f)).dp,
                                ),
                                selected = route == destination,
                                onClick = {
                                    navController.navigate(destination) {
                                        popUpTo(MODULAR_HOME) { saveState = true }
                                        launchSingleTop = true
                                        restoreState = true
                                    }
                                },
                                icon = { Icon(painterResource(icon), null) },
                                label = {
                                    Text(
                                        stringResource(label),
                                        modifier = Modifier.requiredWidth(labelWidth),
                                        style = if (fontScale > 1.4f) {
                                            MaterialTheme.typography.labelSmall
                                        } else {
                                            MaterialTheme.typography.labelMedium
                                        },
                                        minLines = if (fontScale > 1.4f) 2 else 1,
                                        maxLines = 2,
                                        overflow = TextOverflow.Ellipsis,
                                        textAlign = TextAlign.Center,
                                    )
                                },
                            )
                        }
                    }
                }
            }
        },
    ) { padding ->
        Column(Modifier.padding(padding)) {
            if (pilotState.awaitingAudioProfile) {
                ModularPhoneLinkBanner()
            } else {
                if (showPhoneLinkBanner(connection, phoneLinkBlocked, phoneLinkSyncing)) {
                    if (phoneLinkSyncing) ModularPhoneLinkSyncingBanner() else ModularPhoneLinkBanner()
                }
                (connection as? ModularPilotConnection.Reconnecting)?.let {
                    ModularReconnectingBanner(it.failure, onRetry)
                }
                lost?.let { ModularLostBanner(it.failure, onRetry) }
            }
            readOnlyConnection?.let { ModularReadOnlyBanner(it.reason, onRetry) }
            snapshot.profileStoreFailure?.let { ModularProfileStoreFailureBanner(it) }
            if (pendingWrites.isNotEmpty()) ModularWritePendingBanner()
            writeFeedback?.let { ModularWriteFeedbackCard(it) }
            storedPresetFeedback?.let {
                ModularStoredPresetFeedbackCard(it, onDismissStoredPresetFeedback)
            }
            CompositionLocalProvider(
                LocalPendingSettingWrites provides pendingWrites,
                LocalSettingsReadOnly provides (readOnly || pendingWrites.isNotEmpty()),
                LocalSettingAvailability provides content.availability,
                LocalSettingControls provides content.controls,
            ) {
                NavHost(
                    navController,
                    startDestination = MODULAR_HOME,
                    modifier = Modifier.weight(1f).alpha(if (lost != null) 0.55f else 1f),
                    enterTransition = NavTransitions.enter,
                    exitTransition = NavTransitions.exit,
                    popEnterTransition = NavTransitions.popEnter,
                    popExitTransition = NavTransitions.popExit,
                    predictivePopEnterTransition = NavTransitions.predictivePopEnter,
                    predictivePopExitTransition = NavTransitions.predictivePopExit,
                ) {
                    composable(MODULAR_HOME) {
                        SoundOverview(
                            deviceModel = content.deviceModel,
                            settings = settings,
                            hasSound = modeSettings.isNotEmpty(),
                            hasControls = controlSettings.isNotEmpty(),
                            hasComfort = comfortSettings.isNotEmpty(),
                            hasConnections = connectionSettings.isNotEmpty(),
                            hasCase = caseSettings.isNotEmpty(),
                            hasEffects = effectSettings.isNotEmpty(),
                            hasPower = powerSettings.isNotEmpty(),
                            hasEqualizerCategory = "equalizer" in byCategory,
                            macAddress = macAddress,
                            phoneLinkBlocked = phoneLinkBlocked,
                            phoneLinkSyncing = phoneLinkSyncing,
                            preferences = preferences,
                            systemBattery = systemBattery,
                            quickPresets = storedPresets.map { it.name },
                            activeQuickPreset = lastAppliedStoredPreset,
                            onApplyStoredQuickPreset = applyStoredQuickPreset,
                            onEditLayout = { navController.navigate(MODULAR_OVERVIEW_LAYOUT) },
                            onSound = { navController.navigate(MODULAR_SOUND) },
                            onEqualizer = { navController.navigate(MODULAR_EQUALIZER) },
                            onControls = { navController.navigate(MODULAR_CONTROLS) },
                            onComfort = { navController.navigate(MODULAR_COMFORT) },
                            onConnections = { navController.navigate(MODULAR_CONNECTIONS) },
                            onSpatial = { navController.navigate(MODULAR_SPATIAL) },
                            onPower = { navController.navigate(MODULAR_POWER) },
                            onCase = { navController.navigate(MODULAR_CASE) },
                            onAllSettings = { navController.navigate(MODULAR_ALL_SETTINGS) },
                            firmware = content.firmware,
                            setSettings = writeIfWritable,
                        )
                    }
                    composable(MODULAR_SOUND) {
                        SoundModesPage(content.deviceModel, modeSettings, writeIfWritable)
                    }
                    composable(MODULAR_EQUALIZER) {
                        ModularEqualizerPage(
                            settings = equalizerSettings,
                            setSettings = writeIfWritable,
                            setLiveEqualizer = { values ->
                                if (!readOnly && pendingWrites.isEmpty()) setLiveEqualizer(values)
                            },
                            connectionReadOnly = readOnly,
                        )
                    }
                    composable(MODULAR_CONTROLS) {
                        SoundControlsPage(controlSettings, writeIfWritable)
                    }
                    composable(MODULAR_COMFORT) {
                        SoundComfortPage(comfortSettings, writeIfWritable)
                    }
                    composable(MODULAR_CONNECTIONS) {
                        SoundConnectionsPage(connectionSettings, writeIfWritable) {
                            val canManageSources = !readOnly && pendingWrites.isEmpty() && !peerReadRequiresReconnect
                            if (peerReadRequiresReconnect && connection is ModularPilotConnection.Ready) {
                                ModularPeerReconnectNotice(enabled = !readOnly, onRetry = onRetry)
                            }
                            ModularPeerSources(
                                peers = content.peers,
                                labelMemory = sourceLabelMemory,
                                enabled = canManageSources,
                                onAction = { peer, action -> onPeerAction(pilotState, peer, action) },
                                onRefresh = if (canManageSources) {
                                    {
                                        onRefreshPeers(pilotState)
                                        manualRefreshes.update { it + 1 }
                                    }
                                } else {
                                    null
                                },
                            )
                        }
                    }
                    composable(MODULAR_CASE) {
                        SoundCasePage(caseSettings, writeIfWritable)
                    }
                    composable(MODULAR_SPATIAL) {
                        SoundEffectsPage(effectSettings, writeIfWritable)
                    }
                    composable(MODULAR_POWER) {
                        SoundPowerPage(powerSettings, writeIfWritable)
                    }
                    composable(MODULAR_OVERVIEW_LAYOUT) {
                        OverviewLayoutEditor(content.deviceModel, availableBlocks)
                    }
                    composable(MODULAR_PROFILES) {
                        ModularProfilesPage(
                            settings = content.settings,
                            localProfileSettings = content.localProfileEntries.map { it.settingId to it.setting },
                            legacyEqualizerProfiles = legacyEqualizerProfiles,
                            setSettings = writeIfWritable,
                        )
                    }
                    composable(MODULAR_PRESETS) {
                        SoundPresetsPage(
                            quickPresets = storedPresets,
                            settings = content.settings,
                            lastAppliedName = lastAppliedStoredPreset,
                            onApplyStoredQuickPreset = applyStoredQuickPreset,
                            onSaveQuickPreset = onSaveQuickPreset,
                            onEdit = { name -> navController.navigate("preset/${Uri.encode(name)}") },
                            onDeleteQuickPreset = onDeleteQuickPreset,
                            notice = storedPresetFailure?.let { failure ->
                                { Text(stringResource(failure.summaryRes()), Modifier.padding(20.dp)) }
                            },
                        )
                    }
                    composable(
                        MODULAR_PRESET_EDITOR,
                        arguments = listOf(
                            navArgument("name") {
                                type = NavType.StringType
                            },
                        ),
                    ) { current ->
                        val preset = storedPresets.find { it.name == current.arguments?.getString("name") }
                        if (preset != null) {
                            SoundPresetEditorPage(
                                quickPreset = preset,
                                settings = content.settings.toMap(),
                                onSetQuickPresetFieldEnabled = onSetQuickPresetFieldEnabled,
                                onSaveQuickPreset = { onSaveQuickPreset(preset.name) },
                            )
                        } else {
                            Text(
                                stringResource(R.string.sound_overview_preset_missing),
                                Modifier.padding(20.dp),
                            )
                        }
                    }
                    composable(MODULAR_APP_SETTINGS) {
                        SettingsPage(
                            onBackClick = { navController.popBackStack() },
                            embedded = true,
                            onNotificationSettings = { navController.navigate(MODULAR_NOTIFICATIONS) },
                            soundModesViewApplies = soundModesViewApplies(content.deviceModel, settingsById),
                            oneEarbudBadgeApplies = isTws(settingsById),
                            systemBatteryApplies = systemBatteryApplies(activeBatteryShape),
                            systemBatteryTwsApplies = systemBatteryTwsApplies(activeBatteryShape),
                        )
                    }
                    composable(MODULAR_NOTIFICATIONS) {
                        StatusNotificationScreen(
                            onNotificationPermissionGranted = onNotificationPermissionGranted,
                            settingIds = settings.map { it.first },
                            featuredSettingSlots = featuredSettingSlots,
                            onFeaturedSettingSlotChange = onFeaturedSettingSlotChange,
                            quickPresets = storedPresets.map { it.name },
                            quickPresetSlots = quickPresetSlots,
                            onQuickPresetSlotChange = onQuickPresetSlotChange,
                        )
                    }
                    composable(MODULAR_ALL_SETTINGS) {
                        Column(
                            Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(20.dp),
                            verticalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            Text(
                                stringResource(R.string.sound_overview_all_settings),
                                style = MaterialTheme.typography.headlineMedium,
                                modifier = Modifier.semantics { heading() },
                            )
                            if (oneEarbudOnly) SoundOneEarbudNotice()
                            SettingGroup.entries.filter { grouped[it].orEmpty().isNotEmpty() }.forEach { group ->
                                SoundDashboardLink(
                                    group.title(),
                                    null,
                                    group.icon,
                                    onClick = { navController.navigate(groupRoute(group)) },
                                )
                            }
                        }
                    }
                    composable(
                        MODULAR_GROUP,
                        arguments = listOf(
                            navArgument("id") {
                                type = NavType.StringType
                            },
                        ),
                    ) { current ->
                        val group = SettingGroup.entries.firstOrNull {
                            it.id == current.arguments?.getString("id")
                        }
                        val groupSettingList = group?.let { groupSettingsOf(it) }.orEmpty()
                        if (groupSettingList.isEmpty()) {
                            Text(stringResource(R.string.sound_overview_no_settings), Modifier.padding(20.dp))
                        } else {
                            SoundSettingsListPage(groupSettingList, writeIfWritable)
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun ModularPhoneLinkBanner() {
    Surface(
        color = MaterialTheme.colorScheme.errorContainer,
        contentColor = MaterialTheme.colorScheme.onErrorContainer,
        modifier = Modifier.fillMaxWidth().testTag("modular_phone_link_blocked"),
    ) {
        Text(
            stringResource(R.string.modular_phone_link_not_linked),
            modifier = Modifier.padding(horizontal = 16.dp, vertical = 10.dp),
            style = MaterialTheme.typography.bodyMedium,
        )
    }
}

@Composable
private fun ModularPhoneLinkSyncingBanner() {
    Surface(
        color = MaterialTheme.colorScheme.secondaryContainer,
        contentColor = MaterialTheme.colorScheme.onSecondaryContainer,
        modifier = Modifier.fillMaxWidth().testTag("modular_phone_link_syncing"),
    ) {
        Text(
            stringResource(R.string.modular_phone_link_syncing),
            modifier = Modifier.padding(horizontal = 16.dp, vertical = 10.dp),
            style = MaterialTheme.typography.bodyMedium,
        )
    }
}

@Composable
private fun ModularWritePendingBanner() {
    Surface(
        color = MaterialTheme.colorScheme.secondaryContainer,
        modifier = Modifier
            .fillMaxWidth()
            .semantics { liveRegion = LiveRegionMode.Polite },
    ) {
        Row(
            Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
            Text(
                stringResource(R.string.modular_write_pending),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSecondaryContainer,
            )
        }
    }
}

@Composable
private fun ModularWriteFeedbackCard(feedback: ModularSettingWriteFeedback) {
    val detail = modularWriteOutcomeText(feedback)
    Surface(
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
        modifier = Modifier
            .fillMaxWidth()
            .semantics { liveRegion = LiveRegionMode.Polite },
    ) {
        Column(
            Modifier.padding(horizontal = 16.dp, vertical = 10.dp),
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            Text(
                stringResource(R.string.modular_pilot_write_result),
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.primary,
            )
            Text(
                com.oppzippy.openscq30.lib.bindings.translateSettingId(feedback.settingId),
                style = MaterialTheme.typography.titleSmall,
            )
            Text(detail, style = MaterialTheme.typography.bodySmall)
        }
    }
}

@Composable
private fun modularWriteOutcomeText(feedback: ModularSettingWriteFeedback): String {
    feedback.failure?.let { return stringResource(it.summaryRes()) }
    return modularOutcomeText(feedback.outcome)
}

@Composable
private fun modularOutcomeText(outcome: ModularPilotWriteOutcome?): String = when (outcome) {
    null -> ""

    is ModularPilotWriteOutcome.Applied ->
        stringResource(R.string.modular_write_applied_confirmed)

    is ModularPilotWriteOutcome.AlreadyInState ->
        stringResource(R.string.modular_write_already_confirmed)

    is ModularPilotWriteOutcome.Accepted ->
        stringResource(R.string.modular_write_accepted_unconfirmed)

    is ModularPilotWriteOutcome.Rejected -> stringResource(
        R.string.modular_write_rejected_before_frame,
        stringResource(outcome.reason.summaryRes()),
    )

    is ModularPilotWriteOutcome.Failed -> stringResource(
        R.string.modular_write_not_confirmed,
        stringResource(outcome.failure.summaryRes()),
    )

    is ModularPilotWriteOutcome.SleepAudioPartial -> stringResource(
        R.string.modular_write_partial,
        stringResource(outcome.failure.summaryRes()),
    )

    is ModularPilotWriteOutcome.SleepAudioMismatch ->
        stringResource(R.string.modular_pilot_write_sleep_audio_mismatch)

    ModularPilotWriteOutcome.UnsupportedOutcome ->
        stringResource(R.string.modular_pilot_write_unsupported)
}

@Composable
private fun ModularStoredPresetFeedbackCard(feedback: ModularStoredPresetFeedback, onDismiss: () -> Unit) {
    val title = stringResource(
        when (feedback.action) {
            ModularStoredPresetAction.APPLY -> R.string.modular_preset_feedback_apply
            ModularStoredPresetAction.SAVE -> R.string.modular_preset_feedback_save
            ModularStoredPresetAction.SET_FIELD_ENABLED -> R.string.modular_preset_feedback_toggle
            ModularStoredPresetAction.DELETE -> R.string.modular_preset_feedback_delete
        },
        feedback.name,
    )
    val detail = when (feedback) {
        is ModularStoredPresetFeedback.Failure -> stringResource(feedback.failure.summaryRes())
        is ModularStoredPresetFeedback.Result -> modularStoredPresetResultText(feedback.result)
    }
    Surface(
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
        modifier = Modifier.fillMaxWidth().semantics { liveRegion = LiveRegionMode.Polite },
    ) {
        Column(
            Modifier.padding(horizontal = 16.dp, vertical = 10.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text(
                    title,
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.primary,
                    modifier = Modifier.weight(1f),
                )
                TextButton(onClick = onDismiss) { Text(stringResource(R.string.cancel)) }
            }
            Text(detail, style = MaterialTheme.typography.bodySmall)
        }
    }
}

@Composable
private fun modularStoredPresetResultText(result: ModularPilotStoredPresetResult): String {
    val outcome = result.outcome
    val failure = (outcome as? ModularPilotWriteOutcome.Failed)?.failure
    if (failure is ModularPilotCommandFailure.PresetStopped) {
        val reason = when (failure.reason) {
            ModularPilotPresetStopReason.ReadBackMismatch ->
                stringResource(R.string.modular_preset_stop_read_back_mismatch)

            is ModularPilotPresetStopReason.ConfirmationInterrupted ->
                stringResource(R.string.modular_preset_stop_interrupted)
        }
        val confirmed = buildList {
            failure.confirmed.mode?.let { mode ->
                add(stringResource(R.string.modular_preset_confirmed_mode, stringResource(mode.summaryRes())))
            }
            failure.confirmed.equalizer?.let { curve ->
                add(
                    stringResource(
                        R.string.modular_preset_confirmed_curve,
                        curve.gainsTenths.joinToString(", ") { formatGainTenths(it) },
                    ),
                )
            }
        }.joinToString("; ").ifEmpty { stringResource(R.string.modular_preset_confirmed_none) }
        val omitted = if (result.omittedFields > 0) {
            "\n" + stringResource(R.string.modular_preset_omitted_fields, result.omittedFields)
        } else {
            ""
        }
        return "$reason\n$confirmed$omitted"
    }
    val base = modularOutcomeText(outcome)
    return if (result.omittedFields > 0) {
        "$base\n" + stringResource(R.string.modular_preset_omitted_fields, result.omittedFields)
    } else {
        base
    }
}

@Composable
private fun ModularPeerReconnectNotice(enabled: Boolean, onRetry: () -> Unit) {
    Surface(
        color = MaterialTheme.colorScheme.secondaryContainer,
        modifier = Modifier
            .fillMaxWidth()
            .semantics { liveRegion = LiveRegionMode.Polite },
    ) {
        Column(Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) {
            Text(stringResource(R.string.modular_peer_read_requires_reconnect))
            TextButton(
                onClick = onRetry,
                enabled = enabled,
                modifier = Modifier.testTag("modular_sources_reconnect"),
            ) { Text(stringResource(R.string.modular_pilot_reconnect)) }
        }
    }
}

@Composable
private fun ModularReconnectingBanner(failure: ModularPilotFailure, onRetry: () -> Unit) {
    Surface(
        color = MaterialTheme.colorScheme.secondaryContainer,
        modifier = Modifier
            .fillMaxWidth()
            .testTag("modular_reconnecting_banner")
            .semantics { liveRegion = LiveRegionMode.Polite },
    ) {
        Column(
            Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                Text(
                    stringResource(R.string.sound_overview_reconnecting),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSecondaryContainer,
                    modifier = Modifier.weight(1f),
                )
                Box(Modifier.testTag("modular_reconnecting_reconnect")) {
                    TextButton(
                        onClick = onRetry,
                        modifier = Modifier.testTag("modular_reconnecting_retry"),
                    ) {
                        Text(stringResource(R.string.modular_reconnecting_action))
                    }
                }
            }
            Text(
                stringResource(R.string.modular_reconnecting_detail),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSecondaryContainer,
                modifier = Modifier.testTag("modular_reconnecting_detail"),
            )
            Row(
                modifier = Modifier.testTag("modular_reconnecting_reason"),
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Text(
                    stringResource(R.string.modular_reconnecting_cause_prefix),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSecondaryContainer,
                )
                Text(
                    stringResource(failure.summaryRes()),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSecondaryContainer,
                    modifier = Modifier
                        .weight(1f)
                        .testTag("modular_reconnecting_cause"),
                )
            }
        }
    }
}

@Composable
private fun ModularLostBanner(failure: ModularPilotFailure, onRetry: () -> Unit) {
    Surface(color = MaterialTheme.colorScheme.errorContainer, modifier = Modifier.fillMaxWidth()) {
        Row(
            Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(
                stringResource(R.string.disconnected),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onErrorContainer,
            )
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(
                    stringResource(failure.summaryRes()),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onErrorContainer,
                )
                failure.stage()?.let { stage ->
                    Text(
                        stringResource(R.string.modular_pilot_failure_stage, stringResource(stage.summaryRes())),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onErrorContainer,
                    )
                }
            }
            TextButton(
                onClick = onRetry,
                modifier = Modifier.testTag("modular_lost_reconnect"),
            ) {
                Text(stringResource(R.string.modular_pilot_reconnect))
            }
        }
    }
}

@Composable
private fun ModularReadOnlyBanner(reason: ModularPilotReadOnlyReason, onRetry: () -> Unit) {
    Surface(color = MaterialTheme.colorScheme.secondaryContainer, modifier = Modifier.fillMaxWidth()) {
        Column(
            Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            Text(
                stringResource(R.string.modular_pilot_status_read_only),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSecondaryContainer,
            )
            Text(
                stringResource(reason.summaryRes()),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSecondaryContainer,
            )
            TextButton(onClick = onRetry) { Text(stringResource(R.string.sound_overview_retry)) }
        }
    }
}

@Composable
private fun ModularConnectionStateScreen(
    connection: ModularPilotConnection,
    awaitingAudioProfile: Boolean,
    onBack: () -> Unit,
    onRetry: () -> Unit,
) {
    val connecting = !awaitingAudioProfile && (
        connection is ModularPilotConnection.Connecting ||
            connection is ModularPilotConnection.Reconnecting ||
            connection is ModularPilotConnection.PoweringOff
        )
    val readOnly = connection as? ModularPilotConnection.ReadOnly
    val failed = connection as? ModularPilotConnection.Failed
    val context = androidx.compose.ui.platform.LocalContext.current
    Scaffold(topBar = {
        TopAppBar(title = {
            Text(stringResource(R.string.app_name), maxLines = 1, overflow = TextOverflow.Ellipsis)
        }, navigationIcon = {
            IconButton(onClick = onBack) {
                Icon(painterResource(R.drawable.arrow_back_24px), stringResource(R.string.back))
            }
        })
    }) { padding ->
        Column(
            Modifier.padding(padding).fillMaxSize().verticalScroll(rememberScrollState()).padding(32.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(24.dp, Alignment.CenterVertically),
        ) {
            Surface(
                shape = androidx.compose.foundation.shape.RoundedCornerShape(32.dp),
                color = MaterialTheme.colorScheme.primaryContainer,
            ) {
                if (connecting) {
                    CircularProgressIndicator(Modifier.padding(30.dp).size(38.dp))
                } else {
                    Icon(
                        painterResource(R.drawable.bluetooth_24px),
                        null,
                        Modifier.padding(28.dp).size(44.dp),
                        tint = MaterialTheme.colorScheme.onPrimaryContainer,
                    )
                }
            }
            Text(
                when {
                    connecting -> stringResource(R.string.sound_overview_connecting)

                    connection is ModularPilotConnection.PoweredOff ->
                        stringResource(R.string.modular_pilot_status_powered_off)

                    readOnly != null -> stringResource(R.string.modular_pilot_status_read_only)

                    else -> stringResource(R.string.sound_overview_disconnected)
                },
                style = MaterialTheme.typography.headlineMedium,
                textAlign = TextAlign.Center,
            )
            val detail = when {
                awaitingAudioProfile -> stringResource(R.string.modular_phone_link_not_linked)
                connecting -> stringResource(R.string.sound_overview_connecting_hint)
                readOnly != null -> stringResource(readOnly.reason.summaryRes())
                failed != null -> stringResource(failed.failure.summaryRes())
                else -> stringResource(R.string.sound_overview_disconnected_hint)
            }
            Text(
                detail,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                textAlign = TextAlign.Center,
            )
            if (failed != null) {
                failed.failure.stage()?.let { stage ->
                    Text(
                        stringResource(R.string.modular_pilot_failure_stage, stringResource(stage.summaryRes())),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
            if (!connecting && !awaitingAudioProfile) {
                Button(onClick = onRetry) { Text(stringResource(R.string.sound_overview_retry)) }
            }
            TextButton(onClick = onBack) { Text(stringResource(R.string.sound_overview_devices)) }
        }
    }
}

private fun ModularPilotFailure.stage(): ModularPilotIoStage? = when (this) {
    is ModularPilotFailure.Transport -> stage
    is ModularPilotFailure.Timeout -> stage
    else -> null
}

@Composable
private fun ModularProfileStoreFailureBanner(failure: ModularPilotProfileStoreFailure) {
    Surface(
        color = MaterialTheme.colorScheme.errorContainer,
        modifier = Modifier.fillMaxWidth().semantics { liveRegion = LiveRegionMode.Polite },
    ) {
        Text(
            stringResource(failure.summaryRes()),
            Modifier.padding(horizontal = 16.dp, vertical = 10.dp),
            color = MaterialTheme.colorScheme.onErrorContainer,
            style = MaterialTheme.typography.bodyMedium,
        )
    }
}
