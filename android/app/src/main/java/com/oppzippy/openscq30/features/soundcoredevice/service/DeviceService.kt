package com.oppzippy.openscq30.features.soundcoredevice.service

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.appwidget.AppWidgetManager
import android.bluetooth.BluetoothDevice
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.Binder
import android.os.IBinder
import android.util.Log
import android.widget.Toast
import androidx.core.content.ContextCompat
import androidx.core.content.IntentCompat
import androidx.glance.appwidget.GlanceAppWidgetManager
import androidx.lifecycle.LifecycleService
import androidx.lifecycle.lifecycleScope
import com.oppzippy.openscq30.BuildConfig
import com.oppzippy.openscq30.R
import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import com.oppzippy.openscq30.features.modular.ModularDeviceNotification
import com.oppzippy.openscq30.features.modular.ModularPilotConnection
import com.oppzippy.openscq30.features.modular.ModularPilotState
import com.oppzippy.openscq30.features.modular.ModularPilotSurface
import com.oppzippy.openscq30.features.modular.ModularPilotSurfacePresenter
import com.oppzippy.openscq30.features.modular.ModularPilotSurfaceRevision
import com.oppzippy.openscq30.features.modular.SavedDevicesCatalog
import com.oppzippy.openscq30.features.modular.toSurface
import com.oppzippy.openscq30.features.phonelink.BluetoothAccess
import com.oppzippy.openscq30.features.phonelink.PhoneLinkConfirmedIdentity
import com.oppzippy.openscq30.features.phonelink.PhoneLinkControlGate
import com.oppzippy.openscq30.features.phonelink.PhoneLinkFreshness
import com.oppzippy.openscq30.features.phonelink.PhoneLinkReopenRequest
import com.oppzippy.openscq30.features.phonelink.PhoneLinkSignals
import com.oppzippy.openscq30.features.phonelink.onPhoneLinkReturn
import com.oppzippy.openscq30.features.preferences.Preferences
import com.oppzippy.openscq30.features.quicksettings.LdacTileService
import com.oppzippy.openscq30.features.soundcoredevice.connectionBackends
import com.oppzippy.openscq30.features.statusnotification.storage.FeaturedSettingSlotDao
import com.oppzippy.openscq30.features.statusnotification.storage.QuickPresetSlotDao
import com.oppzippy.openscq30.lib.bindings.OpenScq30Device
import com.oppzippy.openscq30.lib.bindings.OpenScq30Exception
import com.oppzippy.openscq30.lib.bindings.OpenScq30Session
import com.oppzippy.openscq30.lib.bindings.SettingIdValuePair
import com.oppzippy.openscq30.lib.bindings.WriteOutcome
import com.oppzippy.openscq30.lib.bindings.clientSettingAvailability
import com.oppzippy.openscq30.lib.wrapper.Setting
import com.oppzippy.openscq30.lib.wrapper.Value
import com.oppzippy.openscq30.widget.SettingWidget
import dagger.Lazy as DaggerLazy
import dagger.hilt.android.AndroidEntryPoint
import java.util.concurrent.atomic.AtomicReference
import javax.inject.Inject
import kotlin.time.Duration.Companion.milliseconds
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.FlowPreview
import kotlinx.coroutines.Job
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.debounce
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

@OptIn(FlowPreview::class, ExperimentalCoroutinesApi::class)
@AndroidEntryPoint
class DeviceService : LifecycleService() {
    companion object {
        private const val TAG = "DeviceService"

        /** Intent extra for setting mac address when launching service */
        const val INTENT_EXTRA_MAC_ADDRESS = "com.oppzippy.openscq30.macAddress"

        /** Intent extra for a service start that AutoConnectService requested for an OS event. */
        const val INTENT_EXTRA_FROM_SYSTEM_EVENT = "com.oppzippy.openscq30.fromSystemEvent"

        const val NOTIFICATION_CHANNEL_ID = "com.oppzippy.openscq30.notification.DeviceServiceChannel"
        const val NOTIFICATION_ID = 1

        const val ACTION_QUICK_PRESET = BuildConfig.APPLICATION_ID + ".broadcast.QuickPreset"
        const val ACTION_DISCONNECT = BuildConfig.APPLICATION_ID + ".broadcast.Disconnect"
        internal const val ACTION_MODULAR_SURFACE_DISCONNECT =
            BuildConfig.APPLICATION_ID + ".broadcast.ModularSurfaceDisconnect"
        internal const val INTENT_EXTRA_CLOSED_SEQUENCE = "closedSequence"
        internal const val INTENT_EXTRA_MODULAR_SELECTION = "modularSelection"
        const val ACTION_RETRY = BuildConfig.APPLICATION_ID + ".broadcast.Retry"
        const val ACTION_SEND_NOTIFICATION = BuildConfig.APPLICATION_ID + ".broadcast.SendNotification"
        const val ACTION_SET_SETTING_VALUE = BuildConfig.APPLICATION_ID + ".broadcast.SetSettingValue"
        const val ACTION_UPDATE_WIDGET = BuildConfig.APPLICATION_ID + ".broadcast.UPDATE_WIDGET"

        private const val LOST_RETENTION_MILLIS = 5 * 60 * 1000L

        private val ACTIONS = listOf(
            ACTION_DISCONNECT,
            ACTION_MODULAR_SURFACE_DISCONNECT,
            ACTION_QUICK_PRESET,
            ACTION_RETRY,
            ACTION_SEND_NOTIFICATION,
            ACTION_SET_SETTING_VALUE,
            ACTION_UPDATE_WIDGET,
        )

        const val INTENT_EXTRA_PRESET_SLOT_INDEX = "com.oppzippy.openscq30.presetNumber"
        const val INTENT_EXTRA_SETTING_ID = "com.oppzippy.openscq30.settingId"
        const val INTENT_EXTRA_SETTING_VALUE = "com.oppzippy.openscq30.settingValue"

        private val activeConnections = AtomicReference<DeviceServiceConnections?>(null)

        internal fun modularSelectionForSurfaceDisconnect(): Long? =
            activeConnections.get()?.modularSelectionForSurfaceDisconnect()

        private val _isRunning = MutableStateFlow(false)
        val isRunning = _isRunning.asStateFlow()
        private val surfaceOwnership = LegacySurfaceOwnership()
        internal val systemSurfaceOwnership = surfaceOwnership.state

        // A running service is not a connected one: autoconnect needs to tell the two apart to know when to hand
        // its foreground notification over.
        private val _isConnected = MutableStateFlow(false)
        val isConnected = _isConnected.asStateFlow()

        // the connected device's LDAC setting and whether it can be changed, or null without a device that has one
        private val _ldacState = MutableStateFlow<LdacTileState?>(null)
        val ldacState = _ldacState.asStateFlow()
    }

    /** The legacy session is created lazily so the closed-mode path never constructs it. */
    @Inject
    lateinit var legacySession: DaggerLazy<OpenScq30Session>

    private val session: OpenScq30Session
        get() = legacySession.get()

    /** The shared saved-device catalog used by widget updates. */
    @Inject
    lateinit var savedDevices: SavedDevicesCatalog

    @Inject
    lateinit var notificationBuilder: NotificationBuilder

    @Inject
    lateinit var quickPresetSlotDao: QuickPresetSlotDao

    @Inject
    lateinit var featuredSettingSlotDao: FeaturedSettingSlotDao

    @Inject
    lateinit var preferences: Preferences

    /** The single owner of opening, switching and recovering the modular session. */
    @Inject
    lateinit var modularCoordinator: AutoConnectCoordinator

    /** Re-publishes the shared surface state after the foreground notification was rebuilt. */
    @Inject
    lateinit var modularPilotSurfacePresenter: ModularPilotSurfacePresenter

    @Inject
    lateinit var phoneLinkMonitor: com.oppzippy.openscq30.features.phonelink.PhoneLinkMonitor

    /** Process-wide gate that awaits this service's legacy release before a presence event opens modular. */
    @Inject
    lateinit var legacyGate: LegacyConnectionGate

    /**
     * The shared state of the one modular session of the closed mode.
     *
     * The standard screen consumes this flow from #424; the session itself belongs to
     * [ModularDeviceService] and is driven only through [AutoConnectCoordinator].
     */
    val modularPilotState: StateFlow<ModularPilotState>
        get() = modularCoordinator.pilotState

    /**
     * The saved address of the target this service's modular session owns, for in-process selection checks.
     *
     * The screen never receives or renders this address; only the standard view model uses it to attribute
     * the shared state to the selected saved record and to keep an old device's revision out of a new card.
     */
    val modularTargetAddress: StateFlow<String?>
        get() = connections.modularTargetAddress

    /** Whether this service still holds the legacy shared surfaces for its widget cleanup. */
    private var legacySurfacesOwned = false

    /** Identifies this service's registration in [legacyGate]; a replacement service keeps its own. */
    private val legacyGateOwner = Any()

    /**
     * Outlives `lifecycleScope`: the connection handover and the release of a destroyed service finish
     * even after the service lifecycle is cancelled.
     */
    private val connectionsScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    private val connectionController = DeviceConnectionController(
        scope = lifecycleScope,
        connectDevice = { macAddress ->
            val device = session.connectWithBackends(
                connectionBackends(applicationContext, lifecycleScope),
                macAddress,
            )
            try {
                DeviceConnectionManager(device)
            } catch (ex: Exception) {
                device.close()
                throw ex
            }
        },
        onConnectionFailure = { ex ->
            Log.w(TAG, "error connecting to device", ex)
            Toast.makeText(applicationContext, R.string.error_connecting, Toast.LENGTH_SHORT).show()
        },
    )
    val connectionStatusFlow: MutableStateFlow<ConnectionStatus> = connectionController.connectionStatusFlow
    private var lastStartId: Int? = null
    private var lostRetentionJob: Job? = null
    private val phoneLinkGate = PhoneLinkControlGate()
    private var phoneLinkReopen: PhoneLinkReopenRequest? = null

    /** The single owner of the legacy/modular handover; injected fields are read lazily. */
    private val connections: DeviceServiceConnections by lazy {
        DeviceServiceConnections(
            legacy = connectionController,
            modular = modularCoordinator,
            isClosedMode = { preferences.modularSession },
            scope = connectionsScope,
            onLegacySurfacesReleased = { releaseLegacySurfaces() },
            onLegacySurfacesAcquired = { acquireLegacySurfaces() },
            onLegacyReleaseFailure = { failure ->
                Log.w(TAG, "the legacy connection did not release cleanly", failure)
            },
        )
    }

    private var quickPresetNames = connectionStatusFlow.flatMapLatest { connectionStatus ->
        if (connectionStatus is ConnectionStatus.Connected) {
            val device = connectionStatus.deviceManager.device
            quickPresetSlotDao.allNames(device.model()).map { slotNames ->
                // A slot can outlive the preset it points to, so don't offer buttons for presets that were deleted
                existingQuickPresetNames(device)?.let { retainExistingQuickPresets(slotNames, it) } ?: slotNames
            }
        } else {
            flowOf(emptyList())
        }
    }.stateIn(lifecycleScope, SharingStarted.Lazily, emptyList())
    private var featuredSettingIds = connectionStatusFlow.flatMapLatest { connectionStatus ->
        if (connectionStatus is ConnectionStatus.Connected) {
            val device = connectionStatus.deviceManager.device
            featuredSettingSlotDao.allSettingIds(device.model())
        } else {
            flowOf(emptyList())
        }
    }.stateIn(lifecycleScope, SharingStarted.Lazily, emptyList())

    private val broadcastReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            when (intent?.action) {
                ACTION_DISCONNECT -> {
                    Log.i(TAG, "got disconnect request, initiating stop service")
                    // The requested disconnect stops this service; it is not a backend switch (#424).
                    // Publishing the stop before stopSelf lets a still-bound screen release its binding,
                    // so the bound-only service can reach onDestroy (notification/widget Disconnect path).
                    _isRunning.value = false
                    connectionsScope.launch { connections.disconnect() }
                    stopSelf()
                }

                ACTION_MODULAR_SURFACE_DISCONNECT -> {
                    val selection = intent.getLongExtra(INTENT_EXTRA_MODULAR_SELECTION, 0L)
                    val sequence = intent.getLongExtra(INTENT_EXTRA_CLOSED_SEQUENCE, 0L)
                    if (connections.stopAfterSurfaceDisconnect(selection, sequence, ::stopCurrentStart)) {
                        _isRunning.value = false
                    }
                }

                ACTION_RETRY -> {
                    Log.i(TAG, "got retry request")
                    connectionController.retry()
                    sendNotification()
                }

                ACTION_QUICK_PRESET -> {
                    val presetIndex = intent.getIntExtra(INTENT_EXTRA_PRESET_SLOT_INDEX, Int.MIN_VALUE)
                    if (presetIndex == Int.MIN_VALUE) {
                        Log.e(TAG, "got ACTION_QUICK_PRESET, but INTENT_EXTRA_PRESET_SLOT_INDEX is not specified")
                        return
                    }
                    val presetName = quickPresetNames.value.getOrNull(presetIndex)
                    if (presetName == null) {
                        Log.w(TAG, "got ACTION_QUICK_PRESET for slot $presetIndex, but it has no quick preset")
                        showQuickPresetError()
                        return
                    }
                    lifecycleScope.launch {
                        connectionStatusFlow.value.let {
                            if (it is ConnectionStatus.Connected) {
                                val device = it.deviceManager.device
                                session.quickPresetHandler().use { quickPresetHandler ->
                                    try {
                                        val presetExists =
                                            quickPresetHandler.quickPresets(device).any { it.name == presetName }
                                        if (presetExists) {
                                            quickPresetHandler.activate(device, presetName)
                                        } else {
                                            Log.w(TAG, "quick preset $presetName no longer exists, removing its slot")
                                            quickPresetSlotDao.deleteByName(device.model(), presetName)
                                            showQuickPresetError()
                                        }
                                    } catch (ex: OpenScq30Exception) {
                                        Log.e(TAG, "error activating quick preset $presetName", ex)
                                        showQuickPresetError()
                                    }
                                }
                            }
                        }
                    }
                }

                ACTION_SEND_NOTIFICATION -> {
                    sendNotification()
                }

                ACTION_SET_SETTING_VALUE -> {
                    lifecycleScope.launch {
                        val settingId = intent.getStringExtra(INTENT_EXTRA_SETTING_ID)
                        val value =
                            IntentCompat.getParcelableExtra(intent, INTENT_EXTRA_SETTING_VALUE, Value::class.java)
                        if (settingId != null && value != null) {
                            connectionStatusFlow.value.let {
                                if (it is ConnectionStatus.Connected) {
                                    val device = it.deviceManager.device
                                    try {
                                        val outcomes = device.setSettingValues(
                                            listOf(SettingIdValuePair(settingId, value)),
                                        )
                                        if (outcomes.any { outcome -> outcome.outcome !is WriteOutcome.Applied }) {
                                            Log.w(TAG, "device did not apply $settingId: $outcomes")
                                            Toast.makeText(
                                                applicationContext,
                                                R.string.error_changing_settings,
                                                Toast.LENGTH_SHORT,
                                            ).show()
                                        }
                                    } catch (ex: IllegalStateException) {
                                        Log.w(TAG, "device was closed, not setting values", ex)
                                    } catch (ex: OpenScq30Exception) {
                                        Log.e(TAG, "error setting $settingId", ex)
                                        Toast.makeText(
                                            applicationContext,
                                            R.string.error_changing_settings,
                                            Toast.LENGTH_SHORT,
                                        ).show()
                                    }
                                    LdacTileService.requestUpdate(applicationContext)
                                }
                            }
                        } else {
                            Log.e(TAG, "$ACTION_SET_SETTING_VALUE requires settingId and value to be set")
                        }
                    }
                }

                ACTION_UPDATE_WIDGET -> {
                    val appWidgetId =
                        intent.getIntExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, AppWidgetManager.INVALID_APPWIDGET_ID)
                    if (appWidgetId != AppWidgetManager.INVALID_APPWIDGET_ID) {
                        val manager = GlanceAppWidgetManager(applicationContext)
                        val glanceId = try {
                            manager.getGlanceIdBy(appWidgetId)
                        } catch (_: IllegalArgumentException) {
                            // The launcher can remove the widget while this broadcast is queued.
                            return
                        }
                        lifecycleScope.launch {
                            SettingWidget().updateConnectionStatus(
                                applicationContext,
                                { savedDevices.list() },
                                connectionStatusFlow.value,
                                glanceId,
                            )
                        }
                    } else {
                        Log.e(TAG, "tried to update widget without specifying EXTRA_APPWIDGET_ID")
                    }
                }
            }
        }
    }

    /**
     * A lost session starts a new recovery budget when the device becomes reachable again, without waiting for
     * the user to tap Retry.
     */
    private val linkReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            if (intent?.action != BluetoothDevice.ACTION_ACL_CONNECTED) return
            val address = try {
                IntentCompat.getParcelableExtra(
                    intent,
                    BluetoothDevice.EXTRA_DEVICE,
                    BluetoothDevice::class.java,
                )?.address
            } catch (_: SecurityException) {
                null
            } ?: return
            connectionController.retryIfLostFor(address)
        }
    }

    override fun onCreate() {
        super.onCreate()
        if (!preferences.modularSession) {
            // The closed mode leaves the shared surfaces to the modular surface presenter.
            surfaceOwnership.acquire()
            legacySurfacesOwned = true
        }
        legacyGate.install(legacyGateOwner) { macAddress -> connections.submitPresenceOpen(macAddress) }
        createNotificationChannel()

        lifecycleScope.launch { quickPresetNames.collectLatest { sendNotification() } }
        lifecycleScope.launch { featuredSettingIds.collectLatest { sendNotification() } }

        ContextCompat.registerReceiver(
            this,
            broadcastReceiver,
            IntentFilter().apply { ACTIONS.forEach { addAction(it) } },
            ContextCompat.RECEIVER_NOT_EXPORTED,
        )
        ContextCompat.registerReceiver(
            this,
            linkReceiver,
            IntentFilter(BluetoothDevice.ACTION_ACL_CONNECTED),
            ContextCompat.RECEIVER_NOT_EXPORTED,
        )

        lifecycleScope.launch {
            connectionStatusFlow.collectLatest { connectionStatus ->
                when (connectionStatus) {
                    is ConnectionStatus.Recovering -> {
                        // A retry that starts while lost cancels the pending shutdown.
                        lostRetentionJob?.cancel()
                        sendNotification()
                    }

                    is ConnectionStatus.Lost -> {
                        sendNotification()
                        lostRetentionJob?.cancel()
                        lostRetentionJob = lifecycleScope.launch {
                            delay(LOST_RETENTION_MILLIS)
                            if (connectionStatusFlow.value is ConnectionStatus.Lost) {
                                Log.i(TAG, "lost retention expired, stopping service")
                                stopForeground(STOP_FOREGROUND_REMOVE)
                                stopSelf()
                            }
                        }
                    }

                    is ConnectionStatus.Connecting, is ConnectionStatus.Connected -> lostRetentionJob?.cancel()

                    ConnectionStatus.Disconnected -> {
                        lostRetentionJob?.cancel()
                        if (connections.modularUsed) return@collectLatest
                        stopForeground(STOP_FOREGROUND_REMOVE)
                        stopSelf()
                    }

                    ConnectionStatus.AwaitingConnection -> Unit
                }
            }
        }
        lifecycleScope.launch {
            connectionStatusFlow.collectLatest {
                if (it is ConnectionStatus.Connected) {
                    it.deviceManager.watchForChangeNotification.debounce(500.milliseconds).collectLatest {
                        sendNotification()
                    }
                }
            }
        }
        lifecycleScope.launch {
            val widget = SettingWidget()
            connectionStatusFlow.collectLatest { connectionStatus ->
                if (preferences.modularSession) return@collectLatest
                widget.updateAllConnectionStatus(applicationContext, { savedDevices.list() }, connectionStatus)
                if (connectionStatus is ConnectionStatus.Connected) {
                    connectionStatus.deviceManager.watchForChangeNotification.collectLatest {
                        widget.updateAllConnectionStatus(
                            applicationContext,
                            { savedDevices.list() },
                            connectionStatus,
                        )
                    }
                }
            }
        }

        lifecycleScope.launch {
            connectionStatusFlow.collectLatest { connectionStatus ->
                if (preferences.modularSession) return@collectLatest
                if (connectionStatus is ConnectionStatus.Connected) {
                    val device = connectionStatus.deviceManager.device
                    connectionStatus.deviceManager.watchForChangeNotification.collectLatest {
                        _ldacState.value = withContext(Dispatchers.Default) {
                            try {
                                val settings = device.settingsByCategory()
                                    .flatMap { it.settings }
                                    .associate { it.settingId to it.setting }
                                (settings["ldac"] as? Setting.ToggleSetting)?.let { ldac ->
                                    LdacTileState(ldac.value, clientSettingAvailability(settings, "ldac"))
                                }
                            } catch (ex: IllegalStateException) {
                                Log.w(TAG, "device was closed, LDAC unknown", ex)
                                null
                            }
                        }
                        LdacTileService.requestUpdate(applicationContext)
                    }
                } else {
                    _ldacState.value = null
                    LdacTileService.requestUpdate(applicationContext)
                }
            }
        }

        lifecycleScope.launch {
            combine(
                connectionStatusFlow,
                modularCoordinator.pilotState,
                phoneLinkMonitor.snapshot,
            ) { status, state, phoneLink ->
                val modularActive = connections.modularActive
                val ready = state.view.connection is ModularPilotConnection.Ready
                val identity = PhoneLinkConfirmedIdentity(state.sessionToken, state.view.revision)
                val freshness = phoneLinkFreshness(state, phoneLink)
                val physicallyBlocked = freshness.blocked && !freshness.needsFreshSync &&
                    phoneLink.access != BluetoothAccess.Unknown
                if (!modularActive || !freshness.blocked || physicallyBlocked) {
                    phoneLinkReopen = null
                }
                if (modularActive && freshness.needsFreshSync) {
                    phoneLinkReopen = phoneLinkReopen.onPhoneLinkReturn(
                        state.view.connection,
                        identity,
                        state.sequence,
                    ) {
                        modularCoordinator.requestSessionReopen(expectedRevision = state.sequence)
                    }
                }
                connectionConnected(
                    modularOwnsConnection = modularActive,
                    modularReady = ready,
                    legacyConnected = status is ConnectionStatus.Connected,
                    phoneLinkBlocked = freshness.blocked,
                )
            }.collect { _isConnected.value = it }
        }
        phoneLinkMonitor.start()
        activeConnections.set(connections)
        _isRunning.value = true
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        super.onStartCommand(intent, flags, startId)
        lastStartId = startId

        val notification = if (usesModularSurfaces()) modularForegroundNotification() else buildNotification()
        startForeground(NOTIFICATION_ID, notification)
        if (usesModularSurfaces()) modularPilotSurfacePresenter.refresh()

        val macAddress = intent?.getStringExtra(INTENT_EXTRA_MAC_ADDRESS)
        if (macAddress != null) {
            connections.select(
                macAddress,
                fromSystemEvent = intent?.getBooleanExtra(INTENT_EXTRA_FROM_SYSTEM_EVENT, false) == true,
            )
            sendNotification()
        } else if (connectionStatusFlow.value is ConnectionStatus.Lost) {
            // Bringing the app or service back to the foreground starts a fresh recovery budget.
            connectionController.retry()
            sendNotification()
        }

        return START_NOT_STICKY
    }

    private fun stopCurrentStart(): Boolean {
        val startId = lastStartId
        if (startId != null) return stopSelfResult(startId)
        // A service created only by binding has no start ID. Publishing the stop lets its client unbind.
        stopSelf()
        return true
    }

    /** Releases the legacy shared surfaces before the modular session takes them over. */
    private suspend fun releaseLegacySurfaces() {
        if (!legacySurfacesOwned) return
        legacySurfacesOwned = false
        surfaceOwnership.releaseAfter { }
    }

    /** Takes the legacy shared surfaces back when a selection returns to the legacy path. */
    private fun acquireLegacySurfaces() {
        if (legacySurfacesOwned) return
        surfaceOwnership.acquire()
        legacySurfacesOwned = true
    }

    override fun onDestroy() {
        super.onDestroy()
        activeConnections.compareAndSet(connections, null)
        Log.i(TAG, "stopping service")
        phoneLinkMonitor.stop()
        unregisterReceiver(broadcastReceiver)
        unregisterReceiver(linkReceiver)
        cancelNotification()
        stopForeground(STOP_FOREGROUND_REMOVE)
        lostRetentionJob?.cancel()
        connectionsScope.launch {
            connections.stop()
            legacyGate.remove(legacyGateOwner)
        }
        if (legacySurfacesOwned) {
            legacySurfacesOwned = false
            MainScope().launch {
                surfaceOwnership.releaseAfter {
                    SettingWidget().updateAllConnectionStatus(
                        applicationContext,
                        { savedDevices.list() },
                        ConnectionStatus.Disconnected,
                    )
                }
            }
        }
        _ldacState.value = null
        _isConnected.value = false
        LdacTileService.requestUpdate(applicationContext)
        _isRunning.value = false
    }

    override fun onTaskRemoved(rootIntent: Intent?) {
        Log.i(TAG, "task removed, stopping service")
        _isRunning.value = false
        // The task teardown releases the RFCOMM socket and the session before the service stops.
        connectionsScope.launch { connections.stop() }
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
        super.onTaskRemoved(rootIntent)
    }

    /** Returns the names of the quick presets that exist for [device], or null if they could not be fetched. */
    private suspend fun existingQuickPresetNames(device: OpenScq30Device): Set<String>? = try {
        session.quickPresetHandler().use { quickPresetHandler ->
            quickPresetHandler.quickPresets(device).map { it.name }.toSet()
        }
    } catch (ex: OpenScq30Exception) {
        Log.w(TAG, "error fetching quick presets, not checking whether slots refer to existing presets", ex)
        null
    } catch (ex: IllegalStateException) {
        Log.w(TAG, "device was closed, can't fetch quick presets", ex)
        null
    }

    private fun showQuickPresetError() {
        Toast.makeText(applicationContext, R.string.error_activating_quick_preset, Toast.LENGTH_SHORT).show()
    }

    private fun createNotificationChannel() {
        val channel = NotificationChannel(
            NOTIFICATION_CHANNEL_ID,
            getString(R.string.modular_pilot_notification_channel),
            NotificationManager.IMPORTANCE_LOW,
        )
        channel.enableVibration(false)
        channel.enableLights(false)
        channel.setSound(null, null)
        val manager = getSystemService(NotificationManager::class.java)
        manager.createNotificationChannel(channel)
    }

    private fun sendNotification() {
        // The closed mode has one notification publisher: the shared modular surface sink.
        if (usesModularSurfaces()) return
        // Slot collectors may still emit while a stopped service has bound clients.
        if (connectionStatusFlow.value == ConnectionStatus.Disconnected) return
        val notificationManager =
            getSystemService(NOTIFICATION_SERVICE) as NotificationManager
        notificationManager.notify(NOTIFICATION_ID, buildNotification())
    }

    /**
     * Whether the device notification, widget and tile belong to the shared modular surface state.
     *
     * The closed mode turns them over from the moment the service starts; the two paths must never post the
     * same device notification id. `connections.modularActive` also covers a session that stays owned by the
     * modular path after the closed-mode preference is switched off mid-session.
     */
    private fun usesModularSurfaces(): Boolean = preferences.modularSession || connections.modularActive

    /**
     * The owner's phone-link gate result for [state] and the observed [phoneLink].
     *
     * This is the one [PhoneLinkControlGate] of this owner: the connected state, the recovery request
     * and the foreground notification all read this same answer, including the returned-link window
     * (`blocked` + `needsFreshSync`) where every surface must stay read-only.
     */
    private fun phoneLinkFreshness(state: ModularPilotState, phoneLink: PhoneLinkSignals): PhoneLinkFreshness {
        if (!connections.modularActive) {
            phoneLinkGate.reset()
            return PhoneLinkFreshness(blocked = false, needsFreshSync = false)
        }
        val ready = state.view.connection is ModularPilotConnection.Ready
        return phoneLinkGate.update(
            signals = phoneLink,
            address = modularCoordinator.activeTargetAddress(),
            liveSession = ready,
            identity = PhoneLinkConfirmedIdentity(state.sessionToken, state.view.revision),
            ready = ready,
        )
    }

    /**
     * The surface the closed-mode foreground notification is built from.
     *
     * It asks [phoneLinkFreshness] rather than the raw monitor snapshot, so the surface handed to the
     * notification builder is read-only in the same returned-link window (`blocked` + `needsFreshSync`) as
     * the presenter, the root view model and the pilot screen until a fresh confirmed state replaces the one
     * seen before the loss. The shared builder offers quick-preset slots only on a writable Ready surface,
     * so they are dropped from the built notification there; the default empty content carries no slots.
     */
    internal fun modularForegroundSurface(state: ModularPilotState): ModularPilotSurface = state.view.toSurface().let {
        if (it is ModularPilotSurface.Ready &&
            phoneLinkFreshness(state, phoneLinkMonitor.snapshot.value).blocked
        ) {
            it.copy(writable = false)
        } else {
            it
        }
    }

    /**
     * The foreground notification of the closed-mode service, built from the one shared surface state.
     *
     * The modular surface sink posts the same builder's output (with the configured slots) on every
     * revision. Before the first revision - or after an explicit disconnect - a connecting placeholder keeps
     * the foreground service contract until the service stops.
     */
    private fun modularForegroundNotification(): Notification {
        val state = modularCoordinator.pilotState.value
        val revision = ModularPilotSurfaceRevision(state.sequence, state.sessionToken, state.view.revision)
        val surface = modularForegroundSurface(state)
        return ModularDeviceNotification.build(applicationContext, surface, revision)
            ?: ModularDeviceNotification.build(
                applicationContext,
                ModularPilotSurface.Connecting(null),
                revision,
            )
            ?: error("the connecting notification is always present")
    }

    private fun cancelNotification() {
        val notificationManager =
            getSystemService(NOTIFICATION_SERVICE) as NotificationManager
        notificationManager.cancel(NOTIFICATION_ID)
    }

    private fun buildNotification(): Notification = notificationBuilder(
        status = connectionStatusFlow.value,
        quickPresetNames = quickPresetNames.value,
        featuredSettingIds = featuredSettingIds.value,
    )

    private val binder = MyBinder()

    override fun onBind(intent: Intent): IBinder {
        super.onBind(intent)
        return binder
    }

    inner class MyBinder : Binder() {
        fun getService(): DeviceService = this@DeviceService
    }
}
