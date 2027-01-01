package io.github.sckrat.openscl4.features.modular

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.util.Log
import android.widget.Toast
import androidx.core.content.IntentCompat
import androidx.core.net.toUri
import dagger.hilt.EntryPoint
import dagger.hilt.InstallIn
import dagger.hilt.android.EntryPointAccessors
import dagger.hilt.components.SingletonComponent
import io.github.sckrat.openscl4.R
import io.github.sckrat.openscl4.features.autoconnect.AutoConnectCoordinator
import io.github.sckrat.openscl4.features.autoconnect.DisconnectOutcome
import io.github.sckrat.openscl4.features.soundcoredevice.service.DeviceService
import io.github.sckrat.openscl4.lib.wrapper.Value
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * The explicit actions of the session's system surfaces.
 *
 * The notification and the settings widget send their Disconnect, Retry, quick preset and setting write
 * actions here; the receiver hands them to [AutoConnectCoordinator] or [ModularDeviceService], the single
 * owner of the device session. Each request carries the surface revision, session token, process identity
 * and, where applicable, the session revision and target setting; the handler rejects a request of a
 * replaced or previous-process revision before it enters the queue, and the service re-checks the token
 * and revision when it writes. The resulting typed state is published through the shared flow.
 */
class DeviceActionReceiver : BroadcastReceiver() {
    @EntryPoint
    @InstallIn(SingletonComponent::class)
    interface ActionEntryPoint {
        fun coordinator(): AutoConnectCoordinator

        fun presenter(): DeviceSurfacePresenter

        fun modularDeviceService(): ModularDeviceService

        fun storedQuickPresets(): StoredQuickPresetLibrary
    }

    companion object {
        private const val TAG = "DeviceAction"

        /** The process-wide scope of an action; the receiver instance itself is short-lived. */
        private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

        /** The explicit disconnect intent of the notification and the widget. */
        fun disconnectIntent(
            context: Context,
            sequence: Long,
            openId: Long? = null,
            snapshotRevision: Long? = null,
        ): Intent = intent(
            context,
            DeviceActionRequest(
                action = DeviceAction.DISCONNECT,
                sequence = sequence,
                processId = DeviceActionProcess.id,
                openId = openId,
                snapshotRevision = snapshotRevision,
            ),
        )

        /** The retry intent a lost session offers in the notification and the widget. */
        fun retryIntent(
            context: Context,
            sequence: Long,
            openId: Long? = null,
            snapshotRevision: Long? = null,
        ): Intent = intent(
            context,
            DeviceActionRequest(
                action = DeviceAction.RETRY,
                sequence = sequence,
                processId = DeviceActionProcess.id,
                openId = openId,
                snapshotRevision = snapshotRevision,
            ),
        )

        /** The quick preset button of the notification, addressed to the displayed snapshot revision. */
        fun applyStoredQuickPresetIntent(
            context: Context,
            sequence: Long,
            openId: Long?,
            snapshotRevision: Long,
            model: String,
            presetName: String,
            presetRevision: Long,
        ): Intent = intent(
            context,
            DeviceActionRequest(
                action = DeviceAction.QUICK_PRESET,
                sequence = sequence,
                processId = DeviceActionProcess.id,
                openId = openId,
                snapshotRevision = snapshotRevision,
                presetModel = model,
                presetName = presetName,
                presetRevision = presetRevision,
            ),
        )

        /** A widget setting write, addressed to the displayed snapshot revision and session. */
        fun settingIntent(
            context: Context,
            sequence: Long,
            openId: Long?,
            snapshotRevision: Long,
            settingId: String,
            value: Value,
        ): Intent = intent(
            context,
            DeviceActionRequest(
                action = DeviceAction.SET_SETTING,
                sequence = sequence,
                processId = DeviceActionProcess.id,
                openId = openId,
                snapshotRevision = snapshotRevision,
                settingId = settingId,
                value = value,
            ),
        )

        private fun intent(context: Context, request: DeviceActionRequest): Intent =
            Intent(context, DeviceActionReceiver::class.java).apply {
                // PendingIntent equality ignores extras: the data URI makes every revision's action a
                // distinct intent, so an old notification keeps the request it was built for.
                data = request.identityKey().toUri()
                putExtra(DeviceActionRequest.EXTRA_ACTION, request.action.name)
                putExtra(DeviceActionRequest.EXTRA_SEQUENCE, request.sequence)
                putExtra(DeviceActionRequest.EXTRA_PROCESS_ID, request.processId)
                putExtra(
                    DeviceActionRequest.EXTRA_OPEN_ID,
                    request.openId ?: DeviceActionRequest.MISSING_LONG_EXTRA,
                )
                putExtra(
                    DeviceActionRequest.EXTRA_SNAPSHOT_REVISION,
                    request.snapshotRevision ?: DeviceActionRequest.MISSING_LONG_EXTRA,
                )
                request.settingId?.let { putExtra(DeviceActionRequest.EXTRA_SETTING_ID, it) }
                request.value?.let { putExtra(DeviceActionRequest.EXTRA_SETTING_VALUE, it) }
                request.presetModel?.let { putExtra(DeviceActionRequest.EXTRA_PRESET_MODEL, it) }
                request.presetName?.let { putExtra(DeviceActionRequest.EXTRA_PRESET_NAME, it) }
                putExtra(
                    DeviceActionRequest.EXTRA_PRESET_REVISION,
                    request.presetRevision ?: DeviceActionRequest.MISSING_LONG_EXTRA,
                )
            }

        /**
         * Parses one received action intent; an unknown action, missing identity or an absent version
         * sentinel is not a complete request and never reaches the session.
         */
        internal fun requestFromIntent(intent: Intent): DeviceActionRequest? {
            val identity = intent.dataString ?: return null
            if (!identity.startsWith(DeviceActionRequest.URI_PREFIX)) return null
            val openId = intent.getLongExtra(
                DeviceActionRequest.EXTRA_OPEN_ID,
                DeviceActionRequest.MISSING_LONG_EXTRA,
            )
            val snapshotRevision = intent.getLongExtra(
                DeviceActionRequest.EXTRA_SNAPSHOT_REVISION,
                DeviceActionRequest.MISSING_LONG_EXTRA,
            ).takeUnless { it == DeviceActionRequest.MISSING_LONG_EXTRA }
            val presetRevision = intent.getLongExtra(
                DeviceActionRequest.EXTRA_PRESET_REVISION,
                DeviceActionRequest.MISSING_LONG_EXTRA,
            ).takeUnless { it == DeviceActionRequest.MISSING_LONG_EXTRA }
            return DeviceActionRequest.fromExtras(
                action = intent.getStringExtra(DeviceActionRequest.EXTRA_ACTION),
                sequence = intent.getLongExtra(DeviceActionRequest.EXTRA_SEQUENCE, Long.MIN_VALUE)
                    .takeUnless { it == Long.MIN_VALUE },
                processId = intent.getStringExtra(DeviceActionRequest.EXTRA_PROCESS_ID),
                openId = openId,
                snapshotRevision = snapshotRevision,
                settingId = intent.getStringExtra(DeviceActionRequest.EXTRA_SETTING_ID),
                value = IntentCompat.getParcelableExtra(
                    intent,
                    DeviceActionRequest.EXTRA_SETTING_VALUE,
                    Value::class.java,
                ),
                presetModel = intent.getStringExtra(DeviceActionRequest.EXTRA_PRESET_MODEL),
                presetName = intent.getStringExtra(DeviceActionRequest.EXTRA_PRESET_NAME),
                presetRevision = presetRevision,
            )?.takeIf { it.identityKey() == identity }
        }
    }

    override fun onReceive(context: Context, intent: Intent) {
        val request = DeviceActionReceiver.requestFromIntent(intent) ?: return
        val entryPoint = EntryPointAccessors.fromApplication(
            context.applicationContext,
            ActionEntryPoint::class.java,
        )
        // The surfaces have to keep following the session this action starts or ends.
        val presenter = entryPoint.presenter()
        presenter.ensureStarted()
        val coordinator = entryPoint.coordinator()
        val service = entryPoint.modularDeviceService()
        val storedQuickPresets = entryPoint.storedQuickPresets()
        val handler = DeviceActionHandler(
            currentSequence = { coordinator.sessionState.value.sequence },
            currentSnapshotRevision = { coordinator.sessionState.value.view.revision },
            currentOpenId = { coordinator.sessionState.value.sessionToken?.openId },
            processId = DeviceActionProcess.id,
            writesBlocked = { presenter.isControlBlocked() },
            disconnect = { action ->
                val selection = DeviceService.modularSelectionForSurfaceDisconnect()
                disconnectSurfaceSession(coordinator, action) { closedSequence ->
                    if (selection != null) stopClosedModeService(context, closedSequence, selection)
                }
            },
            retry = { action -> coordinator.requestSessionOpen(expectedRevision = action.sequence) },
            applyStoredQuickPreset = { action ->
                val result = applyStoredQuickPreset(action, storedQuickPresets, coordinator.presetApplications) {
                    presenter.isControlBlocked()
                }
                if (result == null || !result.outcome.isAcceptedBySurface()) {
                    showToast(context, R.string.error_activating_quick_preset)
                }
            },
            setSetting = { action ->
                val outcome = applySurfaceSetting(action, service) { presenter.isControlBlocked() }
                if (outcome == null ||
                    outcome is SessionWriteOutcome.Rejected ||
                    outcome is SessionWriteOutcome.Failed
                ) {
                    showToast(context, R.string.error_changing_settings)
                }
            },
        )
        val pendingResult = goAsync()
        scope.launch {
            try {
                when (val result = handler.handle(request)) {
                    is DeviceActionHandler.Result.Accepted -> Unit

                    is DeviceActionHandler.Result.Ignored -> {
                        // STALE_REVISION, STALE_SESSION and PHONE_LINK are dropped without user feedback
                        // like a declined stale action: the published surface already reflects the link
                        // or replacement, and an old notification or widget has no on-screen context
                        // to explain the refusal. The reason is logged for diagnosis.
                        Log.i(TAG, "ignored a stale device action: ${result.reason}")
                    }

                    is DeviceActionHandler.Result.TimedOut ->
                        Log.w(TAG, "the device action ${request.action} exceeded its broadcast budget")
                }
            } finally {
                pendingResult.finish()
            }
        }
    }

    /**
     * The runtime receiver rechecks the closed revision and service selection when the broadcast arrives.
     */
    internal fun stopClosedModeService(context: Context, closedSequence: Long, serviceSelection: Long) {
        val application = context.applicationContext
        application.sendBroadcast(
            Intent(DeviceService.ACTION_MODULAR_SURFACE_DISCONNECT)
                .setPackage(application.packageName)
                .putExtra(DeviceService.INTENT_EXTRA_CLOSED_SEQUENCE, closedSequence)
                .putExtra(DeviceService.INTENT_EXTRA_MODULAR_SELECTION, serviceSelection),
        )
    }

    private fun showToast(context: Context, message: Int) {
        scope.launch {
            withContext(Dispatchers.Main.immediate) {
                Toast.makeText(context.applicationContext, message, Toast.LENGTH_SHORT).show()
            }
        }
    }
}

/**
 * Applies one surface Disconnect request and stops the closed-mode service only when the coordinator
 * confirms that this request, with its sequence and session token, actually released the session.
 *
 * A request of a replaced revision or another session is refused with a typed outcome: the service and
 * the session that replaced it stay untouched.
 */
internal suspend fun disconnectSurfaceSession(
    coordinator: AutoConnectCoordinator,
    request: DeviceActionRequest,
    stopClosedModeService: suspend (closedSequence: Long) -> Unit,
): DisconnectOutcome {
    val outcome = coordinator.disconnectSession(
        expectedSession = request.openId?.let(::ModularSessionToken),
        expectedRevision = request.sequence,
    )
    if (outcome != DisconnectOutcome.DISCONNECTED) return outcome
    val state = coordinator.sessionState.value
    if (state.view.connection !is SessionConnection.Closed) return DisconnectOutcome.STALE_REVISION
    stopClosedModeService(state.sequence)
    return DisconnectOutcome.DISCONNECTED
}

/**
 * Applies one quick preset request of a system surface to the stored record version the surface displayed.
 *
 * A request missing the stored revision, session, view revision or target is refused before the library
 * or the session bridge is called, so an old notification cannot apply whatever version is stored now.
 */
internal suspend fun applyStoredQuickPreset(
    request: DeviceActionRequest,
    storedQuickPresets: StoredQuickPresetLibrary,
    applications: StoredPresetApplications,
    isPhoneLinkBlocked: suspend () -> Boolean = { false },
): SessionStoredPresetResult? {
    val model = request.presetModel ?: return null
    val name = request.presetName ?: return null
    val token = request.openId?.let(::ModularSessionToken) ?: return null
    val snapshotRevision = request.snapshotRevision ?: return null
    val presetRevision = request.presetRevision ?: return null
    val shown = applications.current
    if (shown.sequence != request.sequence || shown.view.revision != snapshotRevision) return null
    return try {
        applications.applyStoredQuickPreset(
            storedQuickPresets,
            StoredQuickPresetTarget(model, name, presetRevision, token, shown.view.generation),
            snapshotRevision,
            isPhoneLinkBlocked,
        )
    } catch (cancellation: CancellationException) {
        throw cancellation
    } catch (_: Exception) {
        null
    }
}

/**
 * Applies one setting write request of a system surface and re-checks the live phone-link gate after
 * the write returns.
 *
 * The gate is read again inside the action budget because the write may have completed after the
 * phone's Bluetooth link was lost; a confirmed outcome from that interval is downgraded to
 * [SessionCommandFailure.Unconfirmed] instead of being presented as success.
 */
internal suspend fun applySurfaceSetting(
    request: DeviceActionRequest,
    service: ModularDeviceService,
    isPhoneLinkBlocked: suspend () -> Boolean = { false },
): SessionWriteOutcome? {
    val settingId = request.settingId ?: return null
    val value = request.value ?: return null
    val snapshotRevision = request.snapshotRevision ?: return null
    val token = request.openId?.let(::ModularSessionToken) ?: return null
    val outcome = try {
        service.writeSetting(settingId, value, snapshotRevision, token).toSessionWriteOutcome()
    } catch (cancellation: CancellationException) {
        throw cancellation
    } catch (_: Exception) {
        null
    } ?: return null
    return outcome.unconfirmedOnPhoneLinkBlock(isPhoneLinkBlocked())
}

/** Whether a preset write outcome counts as accepted; an accepted ACK still waits for fresh state. */
private fun SessionWriteOutcome.isAcceptedBySurface(): Boolean = this is SessionWriteOutcome.Applied ||
    this is SessionWriteOutcome.AlreadyInState ||
    this is SessionWriteOutcome.Accepted
