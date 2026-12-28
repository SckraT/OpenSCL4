package com.oppzippy.openscq30.widget

import android.appwidget.AppWidgetManager
import android.content.Context
import android.content.Intent
import android.util.Log
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.datastore.preferences.core.MutablePreferences
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.booleanPreferencesKey
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.datastore.preferences.core.stringSetPreferencesKey
import androidx.glance.Button
import androidx.glance.ColorFilter
import androidx.glance.GlanceId
import androidx.glance.GlanceModifier
import androidx.glance.GlanceTheme
import androidx.glance.Image
import androidx.glance.ImageProvider
import androidx.glance.LocalContext
import androidx.glance.LocalGlanceId
import androidx.glance.LocalSize
import androidx.glance.action.Action
import androidx.glance.action.clickable
import androidx.glance.appwidget.GlanceAppWidget
import androidx.glance.appwidget.GlanceAppWidgetManager
import androidx.glance.appwidget.RadioButton
import androidx.glance.appwidget.SizeMode
import androidx.glance.appwidget.Switch
import androidx.glance.appwidget.action.actionSendBroadcast
import androidx.glance.appwidget.action.actionStartActivity
import androidx.glance.appwidget.action.actionStartService
import androidx.glance.appwidget.components.CircleIconButton
import androidx.glance.appwidget.components.Scaffold
import androidx.glance.appwidget.components.TitleBar
import androidx.glance.appwidget.cornerRadius
import androidx.glance.appwidget.lazy.LazyColumn
import androidx.glance.appwidget.lazy.items
import androidx.glance.appwidget.provideContent
import androidx.glance.appwidget.state.getAppWidgetState
import androidx.glance.appwidget.state.updateAppWidgetState
import androidx.glance.background
import androidx.glance.currentState
import androidx.glance.layout.Alignment
import androidx.glance.layout.Box
import androidx.glance.layout.Column
import androidx.glance.layout.Row
import androidx.glance.layout.Spacer
import androidx.glance.layout.fillMaxSize
import androidx.glance.layout.fillMaxWidth
import androidx.glance.layout.height
import androidx.glance.layout.padding
import androidx.glance.layout.size
import androidx.glance.layout.width
import androidx.glance.text.FontWeight
import androidx.glance.text.Text
import androidx.glance.text.TextAlign
import androidx.glance.text.TextStyle
import com.oppzippy.openscq30.R
import com.oppzippy.openscq30.features.modular.ModularPilotActionReceiver
import com.oppzippy.openscq30.features.modular.ModularPilotCatalogEntry
import com.oppzippy.openscq30.features.modular.ModularPilotFailure
import com.oppzippy.openscq30.features.modular.ModularPilotSettingKind
import com.oppzippy.openscq30.features.modular.ModularPilotSurface
import com.oppzippy.openscq30.features.modular.ModularPilotSurfaceRevision
import com.oppzippy.openscq30.features.modular.ModularPilotTransportFailure
import com.oppzippy.openscq30.features.modular.deviceLabel
import com.oppzippy.openscq30.features.modular.formatGainTenths
import com.oppzippy.openscq30.features.modular.legacyDeviceModelKey
import com.oppzippy.openscq30.features.modular.modularModeSummaryRes
import com.oppzippy.openscq30.features.modular.toClientSettingAvailability
import com.oppzippy.openscq30.features.soundcoredevice.service.ConnectionStatus
import com.oppzippy.openscq30.features.soundcoredevice.service.DeviceService
import com.oppzippy.openscq30.lib.bindings.AvailabilityReason
import com.oppzippy.openscq30.lib.bindings.ClientSettingAvailability
import com.oppzippy.openscq30.lib.bindings.ClientSettingControl
import com.oppzippy.openscq30.lib.bindings.OpenScq30Session
import com.oppzippy.openscq30.lib.bindings.translateDeviceModel
import com.oppzippy.openscq30.lib.bindings.translateSettingId
import com.oppzippy.openscq30.lib.bindings.translateValue
import com.oppzippy.openscq30.lib.wrapper.PairedDevice
import com.oppzippy.openscq30.lib.wrapper.Select
import com.oppzippy.openscq30.lib.wrapper.Setting
import com.oppzippy.openscq30.lib.wrapper.Value
import com.oppzippy.openscq30.lib.wrapper.toValue
import com.oppzippy.openscq30.ui.sound.availabilityReasonText
import com.oppzippy.openscq30.ui.sound.settingAvailability
import com.oppzippy.openscq30.ui.sound.settingsPresentation
import com.oppzippy.openscq30.ui.theme.OpenSCQ30GlanceTheme
import dagger.hilt.EntryPoint
import dagger.hilt.InstallIn
import dagger.hilt.android.EntryPointAccessors
import dagger.hilt.components.SingletonComponent
import java.math.BigDecimal
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import kotlinx.coroutines.CancellationException
import kotlinx.serialization.ExperimentalSerializationApi
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonIgnoreUnknownKeys

@Serializable
internal sealed class SettingWidgetState {
    @Serializable
    data class Disconnected(val pairedDevices: List<PairedDevice>) : SettingWidgetState()

    @Serializable
    data class Connecting(val deviceName: String) : SettingWidgetState()

    @Serializable
    data class Recovering(val deviceName: String) : SettingWidgetState()

    @Serializable
    data class Lost(val deviceName: String, val macAddress: String) : SettingWidgetState()

    @Serializable
    data class ConnectedUnconfigured(val deviceName: String) : SettingWidgetState()

    @Serializable
    @OptIn(ExperimentalSerializationApi::class)
    @JsonIgnoreUnknownKeys
    data class Connected(
        val deviceName: String,
        // Older cached snapshots lack rows. Wait for fresh device data before offering controls.
        val rows: List<WidgetSetting> = emptyList(),
    ) : SettingWidgetState()

    /**
     * The modular pilot's confirmed state.
     *
     * Only the public model code, firmware-independent values and write admission codes are persisted; the
     * modular boundary carries no MAC address or serial number, so the widget cannot reveal one. A missing
     * [deviceName] renders the localized fallback name instead of any identifier.
     */
    @Serializable
    @OptIn(ExperimentalSerializationApi::class)
    @JsonIgnoreUnknownKeys
    data class Modular(
        val deviceName: String? = null,
        val firmware: String? = null,
        val mode: String? = null,
        val equalizerGains: List<Int>? = null,
        val ldac: Boolean? = null,
        val connection: String = MODULAR_CONNECTION_READY,
        /** The surface revision the actions in this widget state are addressed to. */
        val sequence: Long = 0L,
        /** The session that published the revision, so an action of a replaced session is rejected. */
        val sessionTokenGeneration: Long? = null,
        /** The typed loss cause code, when the session is lost. */
        val failureCode: String? = null,
        /** The session revision of the snapshot, checked again by the service before a widget write. */
        val viewRevision: Long = 0L,
        /** The settings configured for this widget, read from the catalog of the same revision. */
        val rows: List<WidgetSetting> = emptyList(),
        val canRetry: Boolean = true,
    ) : SettingWidgetState()
}

/** Connection codes of [SettingWidgetState.Modular]. */
internal const val MODULAR_CONNECTION_CONNECTING = "CONNECTING"
internal const val MODULAR_CONNECTION_READY = "READY"
internal const val MODULAR_CONNECTION_RECONNECTING = "RECONNECTING"
internal const val MODULAR_CONNECTION_LOST = "LOST"

class SettingWidget : GlanceAppWidget() {
    companion object {
        const val TAG = "SettingWidget"
        val STATE_KEY = stringPreferencesKey("setting")
        val COMPACT_LAYOUT_KEY = booleanPreferencesKey("compactLayout")

        fun settingIdsKey(deviceModel: String): Preferences.Key<Set<String>> =
            stringSetPreferencesKey("settingIds-$deviceModel")
    }

    override val sizeMode: SizeMode = SizeMode.Exact

    @EntryPoint
    @InstallIn(SingletonComponent::class)
    interface SettingWidgetHiltEntryPoint {
        fun preferences(): com.oppzippy.openscq30.features.preferences.Preferences
    }

    override suspend fun provideGlance(context: Context, id: GlanceId) {
        // see: [Feature Request] Support for Hilt in GlanceAppWidget https://issuetracker.google.com/issues/218520083
        val hiltEntryPoint =
            EntryPointAccessors.fromApplication<SettingWidgetHiltEntryPoint>(context.applicationContext)
        val applicationPreferences = hiltEntryPoint.preferences()

        provideContent {
            val widgetPreferences = currentState<Preferences>()
            val state: SettingWidgetState? =
                widgetPreferences[STATE_KEY]?.let { Json.decodeFromString<SettingWidgetState?>(it) }
            val prefersDynamicColor by applicationPreferences.dynamicColorFlow.collectAsState()
            val isCompactLayout = widgetPreferences[COMPACT_LAYOUT_KEY] ?: false

            Content(
                context = context,
                state = state,
                prefersDynamicColor = prefersDynamicColor,
                isCompactLayout = isCompactLayout,
            )
        }
    }

    suspend fun updatePairedDevices(context: Context, pairedDevices: List<PairedDevice>) {
        val manager = GlanceAppWidgetManager(context)
        manager.getGlanceIds(javaClass).forEach { glanceId ->
            var isChanged = false
            updateAppWidgetState(context, glanceId) { preferences ->
                preferences[STATE_KEY]?.let { stateJson ->
                    isChanged = try {
                        val state = Json.decodeFromString<SettingWidgetState>(stateJson)
                        state is SettingWidgetState.Disconnected
                    } catch (ex: Exception) {
                        Log.w(TAG, "error decoding widget state", ex)
                        true
                    }
                    if (isChanged) {
                        preferences[STATE_KEY] =
                            Json.encodeToString<SettingWidgetState>(
                                SettingWidgetState.Disconnected(pairedDevices = pairedDevices),
                            )
                    }
                }
            }
            if (isChanged) {
                update(context, glanceId)
            }
        }
    }

    suspend fun updateAllConnectionStatus(
        context: Context,
        session: OpenScq30Session,
        connectionStatus: ConnectionStatus,
    ) = updateAllConnectionStatus(context, { session.pairedDevices() }, connectionStatus)

    internal suspend fun updateAllConnectionStatus(
        context: Context,
        pairedDevices: suspend () -> List<PairedDevice>,
        connectionStatus: ConnectionStatus,
    ) {
        val manager = GlanceAppWidgetManager(context)

        manager.getGlanceIds(javaClass).forEach { glanceId ->
            updateConnectionStatus(context, pairedDevices, connectionStatus, glanceId)
        }
    }

    /**
     * Publishes one modular surface revision to every placed widget.
     *
     * Each widget keeps its own configured setting ids (`settingIdsKey` of the legacy model key, the same
     * key the configuration screen has always written). The rows are derived from the shared catalog of
     * this revision and only for the ids this widget selected; a configured id that is absent from the
     * catalog is simply not shown, as on the legacy path. The shared state is otherwise identical for all
     * widgets of the model.
     */
    internal suspend fun updateState(
        context: Context,
        surface: ModularPilotSurface,
        revision: ModularPilotSurfaceRevision,
    ): Boolean {
        val manager = GlanceAppWidgetManager(context)
        for (glanceId in manager.getGlanceIds(javaClass)) {
            if (!updateState(context, glanceId, surface, revision)) return false
        }
        return true
    }

    internal suspend fun updateState(
        context: Context,
        glanceId: GlanceId,
        surface: ModularPilotSurface,
        revision: ModularPilotSurfaceRevision,
    ): Boolean {
        val model = surface.deviceLabel
        val selectedIds = if (model != null) {
            getAppWidgetState<Preferences>(context, glanceId)[settingIdsKey(legacyDeviceModelKey(model))].orEmpty()
        } else {
            emptySet()
        }
        val rows = when (surface) {
            is ModularPilotSurface.Ready -> modularWidgetRows(selectedIds, surface)
            is ModularPilotSurface.Reconnecting -> modularWidgetRows(selectedIds, surface)
            else -> emptyList()
        }
        return updateModularWidgetState(context, glanceId) {
            Json.encodeToString<SettingWidgetState>(surface.toWidgetState(revision, rows))
        }
    }

    /**
     * Clears a modular widget state cached by a previous process.
     *
     * Only a persisted [SettingWidgetState.Modular] state is replaced; a legacy widget state keeps its
     * paired-device list and connection controls. The replacement state carries no device identifier.
     */
    internal suspend fun resetStaleModularState(context: Context): Boolean =
        updateModularWidgetState(context) { previous ->
            val current = previous?.let { json ->
                runCatching { Json.decodeFromString<SettingWidgetState>(json) }.getOrNull()
            }
            staleModularReset(current)?.let { Json.encodeToString<SettingWidgetState>(it) }
        }

    private suspend fun updateModularWidgetState(context: Context, replacement: (String?) -> String?): Boolean {
        val manager = GlanceAppWidgetManager(context)
        for (glanceId in manager.getGlanceIds(javaClass)) {
            if (!updateModularWidgetState(context, glanceId, replacement)) return false
        }
        return true
    }

    private suspend fun updateModularWidgetState(
        context: Context,
        glanceId: GlanceId,
        replacement: (String?) -> String?,
    ): Boolean = publishModularWidgetState(
        edit = { change -> updateAppWidgetState(context, glanceId) { change(it) } },
        render = { update(context, glanceId) },
        replacement = replacement,
    )

    suspend fun updateConnectionStatus(
        context: Context,
        session: OpenScq30Session,
        connectionStatus: ConnectionStatus,
        glanceId: GlanceId,
        refreshUnchanged: Boolean = false,
    ) = updateConnectionStatus(
        context,
        { session.pairedDevices() },
        connectionStatus,
        glanceId,
        refreshUnchanged,
    )

    internal suspend fun updateConnectionStatus(
        context: Context,
        pairedDevices: suspend () -> List<PairedDevice>,
        connectionStatus: ConnectionStatus,
        glanceId: GlanceId,
        refreshUnchanged: Boolean = false,
    ) {
        val disconnectedDevices = when (connectionStatus) {
            ConnectionStatus.Disconnected,
            ConnectionStatus.AwaitingConnection,
            -> try {
                pairedDevices()
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (_: Exception) {
                Log.w(TAG, "failed to read paired devices for widget")
                emptyList()
            }

            else -> null
        }
        var isChanged = false
        updateAppWidgetState(context, glanceId) { preferences ->
            val recoveryState = recoveryWidgetState(
                connectionStatus,
                connectionDeviceName(connectionStatus),
            )
            val newState = recoveryState ?: when (connectionStatus) {
                ConnectionStatus.Disconnected,
                ConnectionStatus.AwaitingConnection,
                -> SettingWidgetState.Disconnected(disconnectedDevices.orEmpty())

                is ConnectionStatus.Connecting -> SettingWidgetState.Connecting(connectionStatus.macAddress)

                is ConnectionStatus.Recovering, is ConnectionStatus.Lost ->
                    error("recovery states are handled above")

                is ConnectionStatus.Connected -> {
                    try {
                        val device = connectionStatus.deviceManager.device
                        val settingIds = preferences[settingIdsKey(device.model())]

                        if (settingIds.isNullOrEmpty()) {
                            SettingWidgetState.ConnectedUnconfigured(
                                deviceName = translateDeviceModel(device.model()),
                            )
                        } else {
                            val snapshot = device.settingsByCategory()
                                .flatMap { it.settings }
                                .distinctBy { it.settingId }
                                .associate { it.settingId to it.setting }
                            SettingWidgetState.Connected(
                                deviceName = translateDeviceModel(device.model()),
                                rows = widgetSettings(settingIds, snapshot),
                            )
                        }
                    } catch (ex: IllegalStateException) {
                        Log.w(
                            TAG,
                            "device was closed, assuming we're actually disconnected",
                            ex,
                        )
                        SettingWidgetState.Disconnected(emptyList())
                    }
                }
            }

            val jsonEncodedState = Json.encodeToString(newState)
            if (jsonEncodedState != preferences[STATE_KEY]) {
                preferences[STATE_KEY] = jsonEncodedState
                isChanged = true
            }
        }
        if (isChanged || refreshUnchanged) {
            update(context, glanceId)
        }
    }
}

@Composable
private fun Content(
    context: Context,
    state: SettingWidgetState?,
    prefersDynamicColor: Boolean,
    isCompactLayout: Boolean,
) {
    OpenSCQ30GlanceTheme(dynamicColor = prefersDynamicColor) {
        Scaffold(
            modifier = GlanceModifier.fillMaxSize(),
            titleBar = {
                val titleText = when (state) {
                    is SettingWidgetState.Connected -> state.deviceName

                    is SettingWidgetState.ConnectedUnconfigured -> state.deviceName

                    is SettingWidgetState.Connecting -> state.deviceName

                    is SettingWidgetState.Recovering -> state.deviceName

                    is SettingWidgetState.Lost -> state.deviceName

                    is SettingWidgetState.Modular ->
                        state.deviceName
                            ?: context.getString(R.string.modular_pilot_surface_unknown_device)

                    is SettingWidgetState.Disconnected, null -> context.getString(R.string.disconnected)
                }

                // Smaller title bar with less padding when displaying multiple settings so that more fit without having
                // to scroll down
                if (state is SettingWidgetState.Connected && state.rows.size > 1) {
                    Row(
                        modifier = GlanceModifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 4.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Image(
                            modifier = GlanceModifier.size(24.dp),
                            provider = ImageProvider(R.drawable.openscq30_logo_foreground),
                            contentDescription = "",
                            colorFilter = ColorFilter.tint(GlanceTheme.colors.onSurface),
                        )
                        Spacer(GlanceModifier.width(4.dp))
                        Text(
                            titleText,
                            modifier = GlanceModifier.defaultWeight(),
                            style = TextStyle(
                                color = GlanceTheme.colors.onSurface,
                                fontWeight = FontWeight.Medium,
                                fontSize = 16.sp,
                            ),
                            maxLines = 1,
                        )
                        CircleIconButton(
                            modifier = GlanceModifier.size(32.dp),
                            imageProvider = ImageProvider(R.drawable.arrow_back_24px),
                            contentDescription = context.getString(R.string.disconnect),
                            backgroundColor = null,
                            // Not sure why, but for some reason actions don't seem to work when the CircleIconButton
                            // is in the TitleBar. If I copy the button from here and put it somewhere else, it works in
                            // the other location, but not here. As a workaround, we can pass a function instead and
                            // directly call context.sendBroadcast. It's a very strange issue, so it's possible I'm
                            // doing something wrong.
                            onClick = { sendDisconnect(context) },
                        )
                    }
                } else {
                    TitleBar(
                        startIcon = ImageProvider(R.drawable.openscq30_logo_foreground),
                        title = titleText,
                    ) {
                        if (state is SettingWidgetState.Connected ||
                            state is SettingWidgetState.ConnectedUnconfigured ||
                            state is SettingWidgetState.Recovering ||
                            state is SettingWidgetState.Lost
                        ) {
                            CircleIconButton(
                                imageProvider = ImageProvider(R.drawable.arrow_back_24px),
                                contentDescription = context.getString(R.string.disconnect),
                                backgroundColor = null,
                                // Not sure why, but for some reason actions don't seem to work when the CircleIconButton
                                // is in the TitleBar. If I copy the button from here and put it somewhere else, it works in
                                // the other location, but not here. As a workaround, we can pass a function instead and
                                // directly call context.sendBroadcast. It's a very strange issue, so it's possible I'm
                                // doing something wrong.
                                onClick = { sendDisconnect(context) },
                            )
                        }
                    }
                }
            },
        ) {
            if (state == null) {
                Disconnected(context, emptyList())
            } else {
                when (state) {
                    is SettingWidgetState.Disconnected -> Disconnected(context, state.pairedDevices)

                    is SettingWidgetState.Connecting -> Connecting(context, state.deviceName)

                    is SettingWidgetState.Recovering -> Recovering(context)

                    is SettingWidgetState.Lost -> Lost(context)

                    is SettingWidgetState.ConnectedUnconfigured -> ConnectedUnconfigured(context)

                    is SettingWidgetState.Connected -> Connected(
                        context = context,
                        rows = state.rows,
                        isCompactLayout = isCompactLayout,
                    )

                    is SettingWidgetState.Modular -> ModularContent(context, state)
                }
            }
        }
    }
}

@Composable
private fun Disconnected(context: Context, pairedDevices: List<PairedDevice>) {
    LazyColumn {
        items(pairedDevices) { pairedDevice ->
            Column {
                Row(
                    modifier = GlanceModifier
                        .clickable(actionConnectToPairedDevice(context, pairedDevice.macAddress))
                        .fillMaxWidth()
                        .padding(horizontal = 12.dp, vertical = 6.dp)
                        .background(GlanceTheme.colors.surfaceVariant)
                        .cornerRadius(8.dp),
                ) {
                    val textStyle = TextStyle(
                        color = GlanceTheme.colors.onSurfaceVariant,
                    )
                    Text(translateDeviceModel(pairedDevice.model), style = textStyle)
                    Spacer(GlanceModifier.defaultWeight())
                    Text(pairedDevice.macAddress, style = textStyle)
                }
                Spacer(GlanceModifier.height(4.dp))
            }
        }
    }
}

@Composable
private fun Connecting(context: Context, deviceName: String) {
    Box(GlanceModifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        Text(context.getString(R.string.connecting_to, deviceName))
    }
}

@Composable
private fun Recovering(context: Context) {
    Box(GlanceModifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        Text(context.getString(R.string.sound_overview_reconnecting))
    }
}

@Composable
private fun Lost(context: Context) {
    Column(
        modifier = GlanceModifier.fillMaxSize().padding(12.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(context.getString(R.string.sound_overview_disconnected))
        Spacer(GlanceModifier.height(8.dp))
        Button(
            text = context.getString(R.string.sound_overview_retry),
            onClick = actionSendBroadcast(
                Intent().apply {
                    `package` = context.packageName
                    action = DeviceService.ACTION_RETRY
                },
            ),
        )
    }
}

@Composable
private fun ModularContent(context: Context, state: SettingWidgetState.Modular) {
    Column(
        modifier = GlanceModifier.fillMaxSize().padding(horizontal = 12.dp, vertical = 6.dp),
    ) {
        val status = when (state.connection) {
            MODULAR_CONNECTION_CONNECTING -> context.getString(R.string.modular_pilot_status_connecting)
            MODULAR_CONNECTION_RECONNECTING -> context.getString(R.string.modular_pilot_status_reconnecting)
            MODULAR_CONNECTION_LOST -> context.getString(R.string.sound_overview_disconnected)
            else -> null
        }
        status?.let { Text(it, style = defaultTextStyle()) }
        state.failureCode?.let { code ->
            modularFailureSummaryRes(code)?.let { failureRes ->
                Text(context.getString(failureRes), style = defaultTextStyle())
            }
        }
        state.firmware?.let { firmware ->
            Text(
                context.getString(R.string.modular_pilot_firmware) + ": " + firmware,
                style = defaultTextStyle(),
            )
        }
        state.mode?.let { mode ->
            modularModeSummaryRes(mode)?.let { modeRes ->
                Text(
                    context.getString(R.string.modular_pilot_widget_mode) + ": " + context.getString(modeRes),
                    style = defaultTextStyle(),
                )
            }
        }
        state.equalizerGains?.let { gains ->
            Text(
                context.getString(R.string.modular_pilot_widget_equalizer) + ": " +
                    gains.joinToString(" · ") { formatGainTenths(it) },
                style = defaultTextStyle(),
            )
        }
        state.ldac?.let { enabled ->
            Text(
                context.getString(R.string.modular_pilot_widget_ldac) + ": " +
                    context.getString(if (enabled) R.string.modular_pilot_ldac_on else R.string.modular_pilot_ldac_off),
                style = defaultTextStyle(),
            )
        }
        if (state.rows.isNotEmpty()) {
            Spacer(GlanceModifier.height(4.dp))
            LazyColumn(modifier = GlanceModifier.fillMaxWidth().defaultWeight()) {
                items(state.rows) { row ->
                    Box(GlanceModifier.fillMaxWidth().padding(bottom = 4.dp)) {
                        WidgetSettingRow(context, row, isCompactLayout = false) { settingId, value ->
                            modularSetSettingAction(context, state, settingId, value)
                        }
                    }
                }
            }
        }
        Spacer(GlanceModifier.height(6.dp))
        Row(modifier = GlanceModifier.fillMaxWidth()) {
            if (state.connection == MODULAR_CONNECTION_LOST && state.canRetry) {
                Button(
                    text = context.getString(R.string.sound_overview_retry),
                    onClick = actionSendBroadcast(
                        ModularPilotActionReceiver.retryIntent(
                            context,
                            state.sequence,
                            state.sessionTokenGeneration,
                            state.viewRevision,
                        ),
                    ),
                    modifier = GlanceModifier.defaultWeight(),
                )
            }
            Button(
                text = context.getString(R.string.disconnect),
                onClick = actionSendBroadcast(
                    ModularPilotActionReceiver.disconnectIntent(
                        context,
                        state.sequence,
                        state.sessionTokenGeneration,
                        state.viewRevision,
                    ),
                ),
                modifier = GlanceModifier.defaultWeight(),
            )
        }
    }
}

/** A widget write action bound to the displayed widget snapshot's session, sequence and revision. */
private fun modularSetSettingAction(
    context: Context,
    state: SettingWidgetState.Modular,
    settingId: String,
    value: Value,
): Action = actionSendBroadcast(
    ModularPilotActionReceiver.settingIntent(
        context,
        state.sequence,
        state.sessionTokenGeneration,
        state.viewRevision,
        settingId,
        value,
    ),
)

private val modularRenderPendingKey = booleanPreferencesKey("modularRenderPending")

/** Writes one widget's projection and keeps its render pending until the host accepts the refresh. */
internal suspend fun publishModularWidgetState(
    edit: suspend ((MutablePreferences) -> Unit) -> Unit,
    render: suspend () -> Unit,
    replacement: (String?) -> String?,
): Boolean {
    var skipped = false
    var renderPending = false
    edit { preferences ->
        if (DeviceService.systemSurfaceOwnership.value.held) {
            skipped = true
            return@edit
        }
        val current = preferences[SettingWidget.STATE_KEY]
        val next = replacement(current)
        if (next != null && next != current) {
            preferences[SettingWidget.STATE_KEY] = next
            preferences[modularRenderPendingKey] = true
        }
        renderPending = preferences[modularRenderPendingKey] == true
    }
    if (skipped) return false
    if (renderPending) {
        render()
        edit { it.remove(modularRenderPendingKey) }
    }
    return true
}

/**
 * The state a stale modular widget state is replaced with, or null when [state] is not modular and must be
 * preserved (the legacy widget keeps its paired-device list and connection controls across a restart).
 */
internal fun staleModularReset(state: SettingWidgetState?): SettingWidgetState? =
    if (state is SettingWidgetState.Modular) {
        SettingWidgetState.Disconnected(pairedDevices = emptyList())
    } else {
        null
    }

/** The persisted widget state of one modular surface revision. */
internal fun ModularPilotSurface.toWidgetState(
    revision: ModularPilotSurfaceRevision,
    rows: List<WidgetSetting> = emptyList(),
): SettingWidgetState = when (this) {
    is ModularPilotSurface.Connecting -> SettingWidgetState.Modular(
        deviceName = deviceLabel,
        connection = MODULAR_CONNECTION_CONNECTING,
        sequence = revision.sequence,
        sessionTokenGeneration = revision.sessionToken?.generation,
        viewRevision = revision.viewRevision,
    )

    is ModularPilotSurface.Ready -> SettingWidgetState.Modular(
        deviceName = deviceLabel,
        firmware = firmware,
        mode = mode?.name,
        equalizerGains = equalizerGains,
        ldac = ldac,
        connection = MODULAR_CONNECTION_READY,
        sequence = revision.sequence,
        sessionTokenGeneration = revision.sessionToken?.generation,
        viewRevision = revision.viewRevision,
        rows = rows,
    )

    is ModularPilotSurface.Reconnecting -> SettingWidgetState.Modular(
        deviceName = deviceLabel,
        firmware = firmware,
        mode = mode?.name,
        equalizerGains = equalizerGains,
        ldac = ldac,
        connection = MODULAR_CONNECTION_RECONNECTING,
        sequence = revision.sequence,
        sessionTokenGeneration = revision.sessionToken?.generation,
        failureCode = failure.failureCode(),
        viewRevision = revision.viewRevision,
        rows = rows,
    )

    is ModularPilotSurface.Lost -> SettingWidgetState.Modular(
        deviceName = deviceLabel,
        connection = MODULAR_CONNECTION_LOST,
        sequence = revision.sequence,
        sessionTokenGeneration = revision.sessionToken?.generation,
        failureCode = failure.failureCode(),
        viewRevision = revision.viewRevision,
        canRetry = canRetry,
    )

    is ModularPilotSurface.Inactive,
    is ModularPilotSurface.Suppressed,
    // The inactive widget state carries no paired-device list: that legacy list contains raw Bluetooth
    // addresses, which the masked modular surfaces never expose.
    -> SettingWidgetState.Disconnected(pairedDevices = emptyList())
}

/** The stable code of a typed pilot failure, persisted instead of a localized string. */
internal fun ModularPilotFailure.failureCode(): String = when (this) {
    is ModularPilotFailure.Transport -> when (failure) {
        ModularPilotTransportFailure.DISCONNECTED -> "TRANSPORT_DISCONNECTED"
        ModularPilotTransportFailure.ACCESS_DENIED -> "TRANSPORT_ACCESS_DENIED"
        else -> "TRANSPORT"
    }

    is ModularPilotFailure.Timeout -> "TIMEOUT"

    is ModularPilotFailure.Encode -> "ENCODE"

    is ModularPilotFailure.Model -> "MODEL"

    is ModularPilotFailure.Closed -> "CLOSED"
}

/** Resource of a persisted failure code used by the widget, or null for an unknown code. */
internal fun modularFailureSummaryRes(code: String): Int? = when (code) {
    "TRANSPORT_DISCONNECTED" -> R.string.modular_pilot_failure_disconnected
    "TRANSPORT_ACCESS_DENIED" -> R.string.modular_pilot_failure_access_denied
    "TRANSPORT" -> R.string.modular_pilot_failure_transport
    "TIMEOUT" -> R.string.modular_pilot_failure_timeout
    "ENCODE" -> R.string.modular_pilot_failure_encode
    "MODEL" -> R.string.modular_pilot_failure_model
    "CLOSED" -> R.string.modular_pilot_failure_closed
    else -> null
}

@Composable
private fun ConnectedUnconfigured(context: Context) {
    val glanceId = LocalGlanceId.current
    val appWidgetId = GlanceAppWidgetManager(LocalContext.current).getAppWidgetId(glanceId)

    Box(GlanceModifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        Button(
            text = context.getString(R.string.configure_widget),
            onClick = actionStartActivity(
                Intent(context, SettingWidgetConfigurationActivity::class.java).apply {
                    Intent.FLAG_ACTIVITY_SINGLE_TOP
                    setPackage(context.packageName)

                    addFlags(Intent.FLAG_ACTIVITY_NO_HISTORY)

                    putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, appWidgetId)
                },
            ),
        )
    }
}

/**
 * A selected setting the widget draws: its control, its value when it cannot be changed, or the reason it has no value
 * to draw.
 */
@Serializable
internal sealed class WidgetSetting {
    @Serializable
    data class Editable(val settingId: String, val setting: Setting) : WidgetSetting()

    /** A confirmed information row: a value the widget can show but never a control. */
    @Serializable
    data class Information(val settingId: String, val setting: Setting) : WidgetSetting()

    @Serializable
    data class ReadOnly(val settingId: String, val setting: Setting, val reason: AvailabilityReason) : WidgetSetting()

    @Serializable
    data class Blocked(val settingId: String, val reason: AvailabilityReason) : WidgetSetting()
}

/**
 * The selected settings the widget can draw, decided from the [snapshot] the device reports. Dependency rules hide a
 * setting whose parent is off, and availability rules keep a setting the device does not let change now, the same way
 * the device settings screen treats them.
 */
internal fun widgetSettings(selectedIds: Collection<String>, snapshot: Map<String, Setting>): List<WidgetSetting> {
    val presentation = settingsPresentation(snapshot)
    return selectedIds.mapNotNull { settingId ->
        val setting = snapshot[settingId] ?: return@mapNotNull null
        if (presentation.controls[settingId] == ClientSettingControl.HIDDEN ||
            presentation.controls[settingId] == ClientSettingControl.DISABLED
        ) {
            return@mapNotNull null
        }
        when (val availability = settingAvailability(presentation.availability, settingId)) {
            is ClientSettingAvailability.Available -> WidgetSetting.Editable(settingId, setting)
            is ClientSettingAvailability.ReadOnly -> WidgetSetting.ReadOnly(settingId, setting, availability.reason)
            is ClientSettingAvailability.Unavailable -> WidgetSetting.Blocked(settingId, availability.reason)
        }
    }
}

/**
 * The configured rows of one widget, derived from the shared catalog of the displayed modular snapshot.
 *
 * The catalog's availability is the shared rule for this revision; the shared presentation rules hide
 * dependent controls and keep unavailable ones with their reason. A configured id absent from the
 * catalog stays absent. A snapshot that is not writable (a read-only identity or a recovering session
 * that retained its values) shows values without controls, so a tap can never issue a write before the
 * session admits one again.
 */
internal fun modularWidgetRows(
    selectedIds: Collection<String>,
    surface: ModularPilotSurface.Ready,
): List<WidgetSetting> = modularWidgetRows(selectedIds, surface.catalog, surface.writable)

/**
 * The configured rows of a recovering widget: the values of the last confirmed catalog stay visible,
 * but every row is read-only until a fresh Ready revision admits writes.
 */
internal fun modularWidgetRows(
    selectedIds: Collection<String>,
    surface: ModularPilotSurface.Reconnecting,
): List<WidgetSetting> = modularWidgetRows(selectedIds, surface.catalog, writable = false)

private fun modularWidgetRows(
    selectedIds: Collection<String>,
    catalog: List<ModularPilotCatalogEntry>,
    writable: Boolean,
): List<WidgetSetting> {
    val catalogById = catalog.associateBy { it.settingId }
    val settings = catalog.associate { it.settingId to it.setting }
    val presentation = settingsPresentation(settings)
    val availability = catalog.associate {
        it.settingId to it.availability.toClientSettingAvailability()
    }
    return selectedIds.mapNotNull { settingId ->
        val entry = catalogById[settingId] ?: return@mapNotNull null
        val control = presentation.controls[settingId]
        if (control == ClientSettingControl.HIDDEN || control == ClientSettingControl.DISABLED) {
            return@mapNotNull null
        }
        val state = settingAvailability(availability, settingId)
        when (entry.kind) {
            // Information is a confirmed value, not a control, whatever its availability says.
            ModularPilotSettingKind.INFORMATION -> WidgetSetting.Information(settingId, entry.setting)

            ModularPilotSettingKind.ACTION -> when (state) {
                is ClientSettingAvailability.Available ->
                    if (writable) {
                        WidgetSetting.Editable(settingId, entry.setting)
                    } else {
                        WidgetSetting.Blocked(settingId, AvailabilityReason.NO_DEVICE_STATE)
                    }

                is ClientSettingAvailability.ReadOnly -> WidgetSetting.Blocked(settingId, state.reason)

                is ClientSettingAvailability.Unavailable -> WidgetSetting.Blocked(settingId, state.reason)
            }

            ModularPilotSettingKind.CONTROL -> when (state) {
                is ClientSettingAvailability.Available ->
                    if (writable) {
                        WidgetSetting.Editable(settingId, entry.setting)
                    } else {
                        WidgetSetting.ReadOnly(settingId, entry.setting, AvailabilityReason.NO_DEVICE_STATE)
                    }

                is ClientSettingAvailability.ReadOnly ->
                    WidgetSetting.ReadOnly(settingId, entry.setting, state.reason)

                is ClientSettingAvailability.Unavailable -> WidgetSetting.Blocked(settingId, state.reason)
            }
        }
    }
}

@Composable
private fun Connected(context: Context, rows: List<WidgetSetting>, isCompactLayout: Boolean) {
    val setValue: (String, Value) -> Action = { settingId, value ->
        actionSetSettingValue(context, settingId, value)
    }
    LazyColumn(modifier = GlanceModifier.fillMaxSize()) {
        items(rows) { row ->
            Box(
                modifier = GlanceModifier.let {
                    if (!isCompactLayout) it.padding(bottom = 6.dp) else it
                },
            ) {
                WidgetSettingRow(context, row, isCompactLayout, setValue)
            }
        }
    }
}

@Composable
private fun WidgetSettingRow(
    context: Context,
    row: WidgetSetting,
    isCompactLayout: Boolean,
    setValue: (String, Value) -> Action,
) {
    when (row) {
        is WidgetSetting.Editable -> ShowSetting(context, row.settingId, row.setting, isCompactLayout, setValue)

        is WidgetSetting.Information -> ReadOnlySettingValue(row.settingId, settingValueText(context, row.setting))

        is WidgetSetting.ReadOnly -> Column(GlanceModifier.fillMaxWidth()) {
            ReadOnlySettingValue(row.settingId, settingValueText(context, row.setting))
            Text(
                context.getString(availabilityReasonText(row.reason)),
                style = defaultTextStyle(),
            )
        }

        is WidgetSetting.Blocked -> ReadOnlySettingValue(
            row.settingId,
            context.getString(availabilityReasonText(row.reason)),
        )
    }
}

private fun settingValueText(context: Context, setting: Setting): String = when (setting) {
    is Setting.ToggleSetting -> context.getString(
        if (setting.value) R.string.sound_overview_on else R.string.sound_overview_off,
    )

    is Setting.ActionSelectSetting -> context.getString(R.string.modular_action_current_unknown)

    else -> translateValue(setting, setting.toValue())
}

@Composable
private fun ShowSetting(
    context: Context,
    settingId: String,
    setting: Setting,
    isCompactLayout: Boolean,
    setValue: (String, Value) -> Action,
) {
    when (setting) {
        is Setting.Action -> {
            Button(
                translateSettingId(settingId),
                onClick = setValue(settingId, true.toValue()),
            )
        }

        is Setting.ActionSelectSetting -> ActionSelect(settingId, setting.setting, setValue)

        is Setting.EqualizerSetting -> {
            val divisor = BigDecimal.ONE.scaleByPowerOfTen(setting.setting.fractionDigits.toInt())
            val scaledValues = setting.value.map { BigDecimal(it.toInt()).divide(divisor) }
            ReadOnlySettingValue(settingId, scaledValues.joinToString(separator = ", ", prefix = "[", postfix = "]"))
        }

        is Setting.I32RangeSetting -> {
            Row {
                Text(translateSettingId(settingId), style = defaultTextStyle())
                Text(setting.value.toString(), style = defaultTextStyle())
            }
        }

        is Setting.ImportStringSetting -> ReadOnlySettingValue(settingId, "")

        is Setting.InformationSetting -> ReadOnlySettingValue(settingId, setting.value)

        is Setting.SelectSetting -> Select(
            context,
            settingId,
            setting.setting,
            setting.value,
            isOptional = false,
            isCompactLayout = isCompactLayout,
            setValue = setValue,
        )

        is Setting.OptionalSelectSetting -> Select(
            context,
            settingId,
            setting.setting,
            setting.value,
            isOptional = true,
            isCompactLayout = isCompactLayout,
            setValue = setValue,
        )

        is Setting.PresetEqualizerProfileSelect -> Select(
            context,
            settingId,
            setting.select,
            setting.value,
            isOptional = true,
            isCompactLayout = isCompactLayout,
            setValue = setValue,
        )

        is Setting.ModifiableSelectSetting -> Select(
            context,
            settingId,
            setting.setting,
            setting.value,
            isOptional = true,
            isCompactLayout = isCompactLayout,
            setValue = setValue,
        )

        is Setting.MultiSelectSetting -> {
            val valueSet = setting.values.toHashSet()
            val values = setting.setting.options.mapIndexed { index, option ->
                if (valueSet.contains(option)) {
                    setting.setting.localizedOptions[index]
                } else {
                    null
                }
            }.filterNotNull().joinToString(", ")
            ReadOnlySettingValue(settingId, values)
        }

        is Setting.MultiSelectWithRemoveSetting -> {
            // option removal is intentionally not implemented here since the button would take up space
            val valueSet = setting.values.toHashSet()
            val values = setting.setting.options.mapIndexed { index, option ->
                if (valueSet.contains(option)) {
                    setting.setting.localizedOptions[index]
                } else {
                    null
                }
            }.filterNotNull().joinToString(", ")
            ReadOnlySettingValue(settingId, values)
        }

        is Setting.ToggleSetting -> {
            Row(GlanceModifier.fillMaxWidth()) {
                Text(translateSettingId(settingId), style = defaultTextStyle())
                Spacer(GlanceModifier.defaultWeight())
                Switch(
                    checked = setting.value,
                    onCheckedChange = setValue(settingId, (!setting.value).toValue()),
                )
                // The scroll bar can get in the way of the switch, so the spacer moves it out of the way
                if (!isCompactLayout) {
                    Spacer(GlanceModifier.width(8.dp))
                }
            }
        }

        is Setting.HueColorPicker -> {
            Row(GlanceModifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Text(translateSettingId(settingId), style = defaultTextStyle())
                Spacer(GlanceModifier.defaultWeight())
                Spacer(GlanceModifier.background(Color.hsv(setting.hue, 1f, 1f)).size(16.dp))
            }
        }

        is Setting.TimeOfDay -> {
            Row(GlanceModifier.fillMaxWidth()) {
                Text(translateSettingId(settingId), style = defaultTextStyle())

                val formatter = DateTimeFormatter.ofLocalizedTime(FormatStyle.SHORT)
                Text(setting.getLocalTime().format(formatter), style = defaultTextStyle())
            }
        }
    }
}

/**
 * Renders an ACK-only action as an explicit set of choice buttons and never as a selected value.
 */
@Composable
private fun ActionSelect(settingId: String, setting: Select, setValue: (String, Value) -> Action) {
    Column(GlanceModifier.fillMaxWidth()) {
        Text(translateSettingId(settingId), style = defaultTextStyle())
        Text(
            LocalContext.current.getString(R.string.modular_action_current_unknown),
            style = defaultTextStyle(),
        )
        setting.options.zip(setting.localizedOptions).forEach { (option, localizedOption) ->
            Button(
                text = localizedOption,
                onClick = setValue(settingId, option.toValue()),
                modifier = GlanceModifier.fillMaxWidth().padding(vertical = 2.dp),
            )
        }
    }
}

@Composable
private fun Select(
    context: Context,
    settingId: String,
    setting: Select,
    value: String?,
    isOptional: Boolean,
    isCompactLayout: Boolean,
    setValue: (String, Value) -> Action,
) {
    val size = LocalSize.current

    Column(GlanceModifier.fillMaxWidth()) {
        Text(translateSettingId(settingId), style = defaultTextStyle())
        if (size.width >= 80.dp * setting.options.size) {
            Row(GlanceModifier.fillMaxWidth()) {
                val buttonModifier = GlanceModifier.defaultWeight()
                if (isOptional) {
                    SelectableButton(
                        modifier = buttonModifier.clickable(
                            setValue(settingId, Value.OptionalStringValue(null)),
                        ),
                        text = context.getString(R.string.none),
                        isSelected = value == null,
                        isCompactLayout = isCompactLayout,
                    )
                }
                var sawFirst = isOptional
                setting.options.zip(setting.localizedOptions).forEach { (option, localizedOption) ->
                    if (sawFirst) {
                        Spacer(GlanceModifier.width(6.dp))
                    } else {
                        sawFirst = true
                    }
                    SelectableButton(
                        modifier = buttonModifier
                            .clickable(setValue(settingId, option.toValue())),
                        text = localizedOption,
                        isSelected = value == option,
                        isCompactLayout = isCompactLayout,
                    )
                }
            }
        } else {
            Column {
                if (isOptional) {
                    RadioButton(
                        text = context.getString(R.string.none),
                        style = defaultTextStyle(),
                        onClick = setValue(settingId, Value.OptionalStringValue(null)),
                        checked = value == null,
                    )
                }
                // Columns can have a maximum of 10 children, so chunk into groups of 10 to allow for up to 90 children
                // (not 100 since the preceding None button takes up 1 slot).
                // In the future, consider passing the LazyColumn context to this function so we can make all of the
                // select options lazy.
                setting.options.zip(setting.localizedOptions).chunked(10).forEach { chunk ->
                    Column {
                        chunk.forEach { (option, localizedOption) ->
                            RadioButton(
                                text = localizedOption,
                                style = defaultTextStyle(),
                                onClick = setValue(settingId, option.toValue()),
                                checked = value == option,
                            )
                        }
                    }
                }
            }
        }
    }
}

/**
 * Use GlanceModifier.clickable to specify the on click action
 */
@Composable
private fun SelectableButton(
    modifier: GlanceModifier = GlanceModifier,
    text: String,
    isSelected: Boolean,
    isCompactLayout: Boolean,
) {
    val backgroundColor =
        if (isSelected) GlanceTheme.colors.primary else GlanceTheme.colors.secondaryContainer
    val textStyle = if (isSelected) {
        TextStyle(color = GlanceTheme.colors.onPrimary, textAlign = TextAlign.Center)
    } else {
        TextStyle(color = GlanceTheme.colors.onSecondaryContainer, textAlign = TextAlign.Center)
    }
    Box(
        // Minimal horizontal padding to reduce the likelihood of truncation due to text wrapping
        modifier = modifier
            .padding(horizontal = 2.dp, vertical = if (isCompactLayout) 4.dp else 8.dp)
            .cornerRadius(4.dp)
            .background(backgroundColor),
        contentAlignment = Alignment.Center,
    ) {
        Text(text, style = textStyle, maxLines = 1)
    }
}

@Composable
private fun ReadOnlySettingValue(settingId: String, value: String) {
    Row(GlanceModifier.fillMaxWidth()) {
        Text(
            modifier = GlanceModifier.defaultWeight(),
            text = translateSettingId(settingId),
            style = defaultTextStyle(),
        )
        Spacer(GlanceModifier.width(4.dp))
        Text(modifier = GlanceModifier.defaultWeight(), text = value, style = defaultTextStyle())
    }
}

@Composable
private fun defaultTextStyle(): TextStyle = TextStyle(color = GlanceTheme.colors.onSurface)

internal fun recoveryWidgetState(connectionStatus: ConnectionStatus, deviceName: String): SettingWidgetState? =
    when (connectionStatus) {
        is ConnectionStatus.Recovering -> SettingWidgetState.Recovering(deviceName)
        is ConnectionStatus.Lost -> SettingWidgetState.Lost(deviceName, connectionStatus.macAddress)
        else -> null
    }

private fun connectionDeviceName(connectionStatus: ConnectionStatus): String {
    val model = connectionStatus.deviceManager?.let { manager ->
        try {
            translateDeviceModel(manager.device.model())
        } catch (ex: IllegalStateException) {
            Log.w("SettingWidget", "device was closed, using the address as its name", ex)
            null
        }
    }
    return model ?: connectionStatus.macAddress.orEmpty()
}

private fun actionConnectToPairedDevice(context: Context, macAddress: String): Action = actionStartService(
    Intent(context, DeviceService::class.java).apply {
        putExtra(DeviceService.INTENT_EXTRA_MAC_ADDRESS, macAddress)
    },
    isForegroundService = true,
)

private fun sendDisconnect(context: Context) {
    context.sendBroadcast(
        Intent().apply {
            `package` = context.packageName
            action = DeviceService.ACTION_DISCONNECT
        },
    )
}

private fun actionSetSettingValue(context: Context, settingId: String, value: Value): Action = actionSendBroadcast(
    Intent().apply {
        `package` = context.packageName
        action = DeviceService.ACTION_SET_SETTING_VALUE
        putExtra(DeviceService.INTENT_EXTRA_SETTING_ID, settingId)
        putExtra(DeviceService.INTENT_EXTRA_SETTING_VALUE, value)
    },
)
