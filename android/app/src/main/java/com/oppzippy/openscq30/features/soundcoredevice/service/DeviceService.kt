package com.oppzippy.openscq30.features.soundcoredevice.service

import android.app.Notification
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.Binder
import android.os.IBinder
import android.util.Log
import androidx.core.content.ContextCompat
import androidx.lifecycle.LifecycleService
import androidx.lifecycle.lifecycleScope
import com.oppzippy.openscq30.BuildConfig
import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import com.oppzippy.openscq30.features.modular.ModularDeviceNotification
import com.oppzippy.openscq30.features.modular.ModularPilotConnection
import com.oppzippy.openscq30.features.modular.ModularPilotProcess
import com.oppzippy.openscq30.features.modular.ModularPilotState
import com.oppzippy.openscq30.features.modular.ModularPilotSurface
import com.oppzippy.openscq30.features.modular.ModularPilotSurfacePresenter
import com.oppzippy.openscq30.features.modular.ModularPilotSurfaceRevision
import com.oppzippy.openscq30.features.modular.toSurface
import com.oppzippy.openscq30.features.phonelink.BluetoothAccess
import com.oppzippy.openscq30.features.phonelink.PhoneLinkControlGate
import com.oppzippy.openscq30.features.phonelink.PhoneLinkFreshness
import com.oppzippy.openscq30.features.phonelink.PhoneLinkMonitor
import com.oppzippy.openscq30.features.phonelink.PhoneLinkReopenRequest
import com.oppzippy.openscq30.features.phonelink.PhoneLinkSignals
import com.oppzippy.openscq30.features.phonelink.onPhoneLinkReturn
import com.oppzippy.openscq30.features.statusnotification.SystemNotificationChannels
import dagger.hilt.android.AndroidEntryPoint
import java.util.concurrent.atomic.AtomicReference
import javax.inject.Inject
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.launch

@AndroidEntryPoint
class DeviceService : LifecycleService() {
    companion object {
        private const val TAG = "DeviceService"

        /** Intent extra for setting mac address when launching service */
        const val INTENT_EXTRA_MAC_ADDRESS = "com.oppzippy.openscq30.macAddress"

        // The old MAC-only PendingIntent can survive an app upgrade. Every current
        // selection names its process and origin, even when it comes from the app itself.
        internal const val INTENT_EXTRA_START_PROCESS = "deviceStartProcess"
        internal const val INTENT_EXTRA_START_SOURCE = "deviceStartSource"
        internal const val INTENT_EXTRA_WIDGET_SEQUENCE = "widgetConnectSequence"

        internal fun stampSelectionStart(
            intent: Intent,
            source: DeviceStartSource,
            process: String = ModularPilotProcess.id,
            widgetSequence: Long? = null,
        ) {
            intent.putExtra(INTENT_EXTRA_START_PROCESS, process)
            intent.putExtra(INTENT_EXTRA_START_SOURCE, source.name)
            if (widgetSequence != null) intent.putExtra(INTENT_EXTRA_WIDGET_SEQUENCE, widgetSequence)
        }

        /** Intent extra for a service start that AutoConnectService requested for an OS event. */
        const val INTENT_EXTRA_FROM_SYSTEM_EVENT = "com.oppzippy.openscq30.fromSystemEvent"
        internal const val INTENT_EXTRA_SYSTEM_OBSERVATION = "com.oppzippy.openscq30.systemObservation"

        const val NOTIFICATION_CHANNEL_ID = SystemNotificationChannels.DEVICE
        const val NOTIFICATION_ID = 1

        const val ACTION_DISCONNECT = BuildConfig.APPLICATION_ID + ".broadcast.Disconnect"
        internal const val ACTION_MODULAR_SURFACE_DISCONNECT =
            BuildConfig.APPLICATION_ID + ".broadcast.ModularSurfaceDisconnect"
        internal const val INTENT_EXTRA_CLOSED_SEQUENCE = "closedSequence"
        internal const val INTENT_EXTRA_MODULAR_SELECTION = "modularSelection"

        private val activeConnections = AtomicReference<DeviceServiceConnections?>(null)

        internal fun modularSelectionForSurfaceDisconnect(): Long? =
            activeConnections.get()?.modularSelectionForSurfaceDisconnect()

        private val _isRunning = MutableStateFlow(false)
        val isRunning = _isRunning.asStateFlow()

        // Autoconnect hands over foreground notification ownership when the device link is ready.
        private val _isConnected = MutableStateFlow(false)
        val isConnected = _isConnected.asStateFlow()
    }

    @Inject
    lateinit var modularCoordinator: AutoConnectCoordinator

    @Inject
    lateinit var modularPilotSurfacePresenter: ModularPilotSurfacePresenter

    @Inject
    lateinit var phoneLinkMonitor: PhoneLinkMonitor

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

    /** Outlives the lifecycle so teardown can finish releasing the session and socket. */
    private val connectionsScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val connections by lazy { DeviceServiceConnections(modularCoordinator, connectionsScope) }
    private var lastStartId: Int? = null
    private val phoneLinkGate = PhoneLinkControlGate()
    private var phoneLinkReopen: PhoneLinkReopenRequest? = null

    private val broadcastReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            when (intent?.action) {
                ACTION_DISCONNECT -> {
                    Log.i(TAG, "got disconnect request, initiating stop service")
                    // Publishing the stop before stopSelf lets a still-bound screen release its binding,
                    // so the bound-only service can reach onDestroy (notification/widget Disconnect path).
                    _isRunning.value = false
                    connectionsScope.launch { connections.stop() }
                    stopSelf()
                }

                ACTION_MODULAR_SURFACE_DISCONNECT -> {
                    val selection = intent.getLongExtra(INTENT_EXTRA_MODULAR_SELECTION, 0L)
                    val sequence = intent.getLongExtra(INTENT_EXTRA_CLOSED_SEQUENCE, 0L)
                    connections.stopAfterSurfaceDisconnect(selection, sequence, ::stopCurrentStart)
                }
            }
        }
    }

    override fun onCreate() {
        super.onCreate()
        ModularDeviceNotification.ensureChannel(applicationContext)
        ContextCompat.registerReceiver(
            this,
            broadcastReceiver,
            IntentFilter(ACTION_DISCONNECT).apply { addAction(ACTION_MODULAR_SURFACE_DISCONNECT) },
            ContextCompat.RECEIVER_NOT_EXPORTED,
        )

        lifecycleScope.launch {
            combine(
                modularTargetAddress,
                modularCoordinator.pilotState,
                phoneLinkMonitor.snapshot,
            ) { target, state, phoneLink ->
                val ready = state.view.connection is ModularPilotConnection.Ready
                val freshness = phoneLinkFreshness(state, phoneLink)
                val physicallyBlocked = freshness.blocked && !freshness.needsFreshSync &&
                    phoneLink.access != BluetoothAccess.Unknown
                if (target == null || !freshness.blocked || physicallyBlocked) {
                    phoneLinkReopen = null
                }
                if (target != null && !state.awaitingAudioProfile && freshness.needsFreshSync) {
                    phoneLinkReopen = phoneLinkReopen.onPhoneLinkReturn(
                        state.view.connection,
                        state.sequence,
                    ) {
                        modularCoordinator.requestSessionReopen(
                            expectedRevision = state.sequence,
                            fromPhoneLinkReturn = true,
                        )
                    }
                }
                target != null && ready && !freshness.blocked
            }.collect { _isConnected.value = it }
        }
        phoneLinkMonitor.start()
        activeConnections.set(connections)
        _isRunning.value = true
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        super.onStartCommand(intent, flags, startId)
        lastStartId = startId

        startForeground(NOTIFICATION_ID, modularForegroundNotification())
        modularPilotSurfacePresenter.refresh()

        val macAddress = intent?.getStringExtra(INTENT_EXTRA_MAC_ADDRESS)
        if (macAddress != null) {
            val state = modularCoordinator.pilotState.value
            val process = intent.getStringExtra(INTENT_EXTRA_START_PROCESS)
            val source = DeviceStartSource.entries.firstOrNull {
                it.name == intent.getStringExtra(INTENT_EXTRA_START_SOURCE)
            }
            val widgetSequence = if (intent.hasExtra(INTENT_EXTRA_WIDGET_SEQUENCE)) {
                intent.getLongExtra(INTENT_EXTRA_WIDGET_SEQUENCE, -1L)
            } else {
                null
            }
            if (!admitDeviceStart(
                    process,
                    source,
                    widgetSequence,
                    ModularPilotProcess.id,
                    state.sequence,
                    state.toSurface() is ModularPilotSurface.Inactive,
                )
            ) {
                // startForegroundService has already committed Android to a
                // foreground service start. Fulfil that contract above, but
                // do not let an old intent select or stop an active/pending device.
                connections.ignoreStart { stopRefusedStart(startId) }
                return START_NOT_STICKY
            }
            // A new start can reach a service that is still bound after it stopped its previous start.
            _isRunning.value = true
            val selected = connections.select(
                macAddress,
                fromSystemEvent = source == DeviceStartSource.AUTO_CONNECT,
                systemObservation = intent.getLongExtra(INTENT_EXTRA_SYSTEM_OBSERVATION, -1L).takeIf { it >= 0L },
                widgetSequence = widgetSequence,
                stopIfRefused = { stopRefusedStart(startId) },
            )
            if (!selected) stopRefusedStart(startId)
        }

        return START_NOT_STICKY
    }

    private fun stopRefusedStart(startId: Int): Boolean = lastStartId == startId && stopStartedService(startId)

    private fun stopCurrentStart(): Boolean {
        val startId = lastStartId
        if (startId != null) return stopStartedService(startId)
        // A service created only by binding has no start ID. Publishing the stop lets its client unbind.
        stopSelf()
        _isRunning.value = false
        return true
    }

    private fun stopStartedService(startId: Int): Boolean {
        if (activeConnections.get() !== connections || !stopSelfResult(startId)) return false
        stopForeground(STOP_FOREGROUND_REMOVE)
        _isRunning.value = false
        return true
    }

    override fun onDestroy() {
        super.onDestroy()
        phoneLinkMonitor.stop()
        unregisterReceiver(broadcastReceiver)
        stopForeground(STOP_FOREGROUND_REMOVE)
        if (activeConnections.compareAndSet(connections, null)) {
            _isConnected.value = false
            _isRunning.value = false
        }
        connectionsScope.launch {
            try {
                connections.stop()
            } finally {
                connectionsScope.cancel()
            }
        }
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

    /**
     * The owner's phone-link gate result for [state] and the observed [phoneLink].
     *
     * This is the one [PhoneLinkControlGate] of this owner: the connected state, the recovery request
     * and the foreground notification all read this same answer, including the returned-link window
     * (`blocked` + `needsFreshSync`) where every surface must stay read-only.
     */
    private fun phoneLinkFreshness(state: ModularPilotState, phoneLink: PhoneLinkSignals): PhoneLinkFreshness {
        if (modularTargetAddress.value == null) {
            phoneLinkGate.reset()
            return PhoneLinkFreshness(blocked = false, needsFreshSync = false)
        }
        val ready = state.view.connection is ModularPilotConnection.Ready
        return phoneLinkGate.update(
            signals = phoneLink,
            address = modularCoordinator.activeTargetAddress(),
            liveSession = ready,
            sessionToken = state.sessionToken,
            ready = ready,
        )
    }

    /**
     * The surface the foreground notification is built from.
     *
     * It asks [phoneLinkFreshness] rather than the raw monitor snapshot, so the surface handed to the
     * notification builder is read-only in the same returned-link window (`blocked` + `needsFreshSync`) as
     * the presenter, the root view model and the pilot screen until a new session is Ready.
     * The shared builder offers quick-preset slots only on a writable Ready surface,
     * so they are dropped from the built notification there; the default empty content carries no slots.
     */
    internal fun modularForegroundSurface(state: ModularPilotState): ModularPilotSurface = state.toSurface().let {
        if (it is ModularPilotSurface.Ready &&
            phoneLinkFreshness(state, phoneLinkMonitor.snapshot.value).blocked
        ) {
            it.copy(writable = false)
        } else {
            it
        }
    }

    /**
     * The foreground notification, built from the one shared surface state.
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

    private val binder = MyBinder()

    override fun onBind(intent: Intent): IBinder {
        super.onBind(intent)
        return binder
    }

    inner class MyBinder : Binder() {
        fun getService(): DeviceService = this@DeviceService
    }
}
