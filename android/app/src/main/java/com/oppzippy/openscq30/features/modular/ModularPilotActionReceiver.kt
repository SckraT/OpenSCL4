package com.oppzippy.openscq30.features.modular

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.util.Log
import android.widget.Toast
import androidx.core.content.IntentCompat
import com.oppzippy.openscq30.R
import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import com.oppzippy.openscq30.features.autoconnect.DisconnectOutcome
import com.oppzippy.openscq30.features.soundcoredevice.service.DeviceService
import com.oppzippy.openscq30.lib.wrapper.Value
import dagger.hilt.EntryPoint
import dagger.hilt.InstallIn
import dagger.hilt.android.EntryPointAccessors
import dagger.hilt.components.SingletonComponent
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * The explicit actions of the pilot's system surfaces.
 *
 * The notification and the settings widget send their Disconnect, Retry, quick preset and setting write
 * actions here; the receiver hands them to [AutoConnectCoordinator] or [ModularDeviceService], the single
 * owner of the pilot session. Each request carries the surface revision, session token, process identity
 * and, where applicable, the session revision and target setting; the handler rejects a request of a
 * replaced or previous-process revision before it enters the queue, and the service re-checks the token
 * and revision when it writes. The resulting typed state is published through the shared flow.
 */
class ModularPilotActionReceiver : BroadcastReceiver() {
    @EntryPoint
    @InstallIn(SingletonComponent::class)
    interface ActionEntryPoint {
        fun coordinator(): AutoConnectCoordinator

        fun presenter(): ModularPilotSurfacePresenter

        fun modularDeviceService(): ModularDeviceService

        fun storedQuickPresets(): StoredQuickPresetLibrary
    }

    companion object {
        private const val TAG = "ModularPilotAction"

        /** The process-wide scope of an action; the receiver instance itself is short-lived. */
        private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

        /** The explicit disconnect intent of the notification and the widget. */
        fun disconnectIntent(
            context: Context,
            sequence: Long,
            sessionGeneration: Long? = null,
            viewRevision: Long? = null,
        ): Intent = intent(
            context,
            ModularPilotActionRequest(
                action = ModularPilotAction.DISCONNECT,
                sequence = sequence,
                processId = ModularPilotProcess.id,
                sessionGeneration = sessionGeneration,
                viewRevision = viewRevision,
            ),
        )

        /** The retry intent a lost session offers in the notification and the widget. */
        fun retryIntent(
            context: Context,
            sequence: Long,
            sessionGeneration: Long? = null,
            viewRevision: Long? = null,
        ): Intent = intent(
            context,
            ModularPilotActionRequest(
                action = ModularPilotAction.RETRY,
                sequence = sequence,
                processId = ModularPilotProcess.id,
                sessionGeneration = sessionGeneration,
                viewRevision = viewRevision,
            ),
        )

        /** The quick preset button of the notification, addressed to the displayed snapshot revision. */
        fun quickPresetIntent(
            context: Context,
            sequence: Long,
            sessionGeneration: Long?,
            viewRevision: Long,
            model: String,
            presetName: String,
            presetRevision: Long,
        ): Intent = intent(
            context,
            ModularPilotActionRequest(
                action = ModularPilotAction.QUICK_PRESET,
                sequence = sequence,
                processId = ModularPilotProcess.id,
                sessionGeneration = sessionGeneration,
                viewRevision = viewRevision,
                presetModel = model,
                presetName = presetName,
                presetRevision = presetRevision,
            ),
        )

        /** A widget setting write, addressed to the displayed snapshot revision and session. */
        fun settingIntent(
            context: Context,
            sequence: Long,
            sessionGeneration: Long?,
            viewRevision: Long,
            settingId: String,
            value: Value,
        ): Intent = intent(
            context,
            ModularPilotActionRequest(
                action = ModularPilotAction.SET_SETTING,
                sequence = sequence,
                processId = ModularPilotProcess.id,
                sessionGeneration = sessionGeneration,
                viewRevision = viewRevision,
                settingId = settingId,
                value = value,
            ),
        )

        private fun intent(context: Context, request: ModularPilotActionRequest): Intent =
            Intent(context, ModularPilotActionReceiver::class.java).apply {
                // PendingIntent equality ignores extras: the data URI makes every revision's action a
                // distinct intent, so an old notification keeps the request it was built for.
                data = Uri.parse(request.identityKey())
                putExtra(ModularPilotActionRequest.EXTRA_ACTION, request.action.name)
                putExtra(ModularPilotActionRequest.EXTRA_SEQUENCE, request.sequence)
                putExtra(ModularPilotActionRequest.EXTRA_PROCESS_ID, request.processId)
                putExtra(
                    ModularPilotActionRequest.EXTRA_SESSION_GENERATION,
                    request.sessionGeneration ?: ModularPilotActionRequest.NO_SESSION_GENERATION,
                )
                putExtra(
                    ModularPilotActionRequest.EXTRA_VIEW_REVISION,
                    request.viewRevision ?: ModularPilotActionRequest.NO_SESSION_GENERATION,
                )
                request.settingId?.let { putExtra(ModularPilotActionRequest.EXTRA_SETTING_ID, it) }
                request.value?.let { putExtra(ModularPilotActionRequest.EXTRA_SETTING_VALUE, it) }
                request.presetModel?.let { putExtra(ModularPilotActionRequest.EXTRA_PRESET_MODEL, it) }
                request.presetName?.let { putExtra(ModularPilotActionRequest.EXTRA_PRESET_NAME, it) }
                putExtra(
                    ModularPilotActionRequest.EXTRA_PRESET_REVISION,
                    request.presetRevision ?: ModularPilotActionRequest.NO_SESSION_GENERATION,
                )
            }

        /**
         * Parses one received action intent; an unknown action, missing identity or an absent version
         * sentinel is not a complete request and never reaches the session.
         */
        internal fun requestFromIntent(intent: Intent): ModularPilotActionRequest? {
            val generation = intent.getLongExtra(
                ModularPilotActionRequest.EXTRA_SESSION_GENERATION,
                ModularPilotActionRequest.NO_SESSION_GENERATION,
            )
            val viewRevision = intent.getLongExtra(
                ModularPilotActionRequest.EXTRA_VIEW_REVISION,
                ModularPilotActionRequest.NO_SESSION_GENERATION,
            ).takeUnless { it == ModularPilotActionRequest.NO_SESSION_GENERATION }
            val presetRevision = intent.getLongExtra(
                ModularPilotActionRequest.EXTRA_PRESET_REVISION,
                ModularPilotActionRequest.NO_SESSION_GENERATION,
            ).takeUnless { it == ModularPilotActionRequest.NO_SESSION_GENERATION }
            return ModularPilotActionRequest.fromExtras(
                action = intent.getStringExtra(ModularPilotActionRequest.EXTRA_ACTION),
                sequence = intent.getLongExtra(ModularPilotActionRequest.EXTRA_SEQUENCE, Long.MIN_VALUE)
                    .takeUnless { it == Long.MIN_VALUE },
                processId = intent.getStringExtra(ModularPilotActionRequest.EXTRA_PROCESS_ID),
                sessionGeneration = generation,
                viewRevision = viewRevision,
                settingId = intent.getStringExtra(ModularPilotActionRequest.EXTRA_SETTING_ID),
                value = IntentCompat.getParcelableExtra(
                    intent,
                    ModularPilotActionRequest.EXTRA_SETTING_VALUE,
                    Value::class.java,
                ),
                presetModel = intent.getStringExtra(ModularPilotActionRequest.EXTRA_PRESET_MODEL),
                presetName = intent.getStringExtra(ModularPilotActionRequest.EXTRA_PRESET_NAME),
                presetRevision = presetRevision,
            )
        }
    }

    override fun onReceive(context: Context, intent: Intent) {
        val request = ModularPilotActionReceiver.requestFromIntent(intent) ?: return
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
        val handler = ModularPilotActionHandler(
            currentSequence = { coordinator.pilotState.value.sequence },
            currentViewRevision = { coordinator.pilotState.value.view.revision },
            currentSessionGeneration = { coordinator.pilotState.value.sessionToken?.generation },
            processId = ModularPilotProcess.id,
            writesBlocked = { presenter.isControlBlocked() },
            disconnect = { action ->
                val selection = DeviceService.modularSelectionForSurfaceDisconnect()
                disconnectSurfaceSession(coordinator, action) { closedSequence ->
                    if (selection != null) stopClosedModeService(context, closedSequence, selection)
                }
            },
            retry = { action -> coordinator.requestSessionOpen(expectedRevision = action.sequence) },
            quickPreset = { action ->
                val result = applySurfaceQuickPreset(action, storedQuickPresets, service) {
                    presenter.isControlBlocked()
                }
                if (result == null || !result.outcome.isAcceptedBySurface()) {
                    showToast(context, R.string.error_activating_quick_preset)
                }
            },
            setSetting = { action ->
                val outcome = applySurfaceSetting(action, service) { presenter.isControlBlocked() }
                if (outcome == null ||
                    outcome is ModularPilotWriteOutcome.Rejected ||
                    outcome is ModularPilotWriteOutcome.Failed
                ) {
                    showToast(context, R.string.error_changing_settings)
                }
            },
        )
        val pendingResult = goAsync()
        scope.launch {
            try {
                when (val result = handler.handle(request)) {
                    is ModularPilotActionHandler.Result.Accepted -> Unit

                    is ModularPilotActionHandler.Result.Ignored -> {
                        // STALE_REVISION, STALE_SESSION and PHONE_LINK are dropped without user feedback
                        // like a declined stale action: the published surface already reflects the link
                        // or replacement, and an old notification or widget has no on-screen context
                        // to explain the refusal. The reason is logged for diagnosis.
                        Log.i(TAG, "ignored a stale pilot action: ${result.reason}")
                    }

                    is ModularPilotActionHandler.Result.TimedOut ->
                        Log.w(TAG, "the pilot action ${request.action} exceeded its broadcast budget")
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
 * confirms that this request, with its revision and session generation, actually released the session.
 *
 * A request of a replaced revision or another session is refused with a typed outcome: the service and
 * the session that replaced it stay untouched.
 */
internal suspend fun disconnectSurfaceSession(
    coordinator: AutoConnectCoordinator,
    request: ModularPilotActionRequest,
    stopClosedModeService: suspend (closedSequence: Long) -> Unit,
): DisconnectOutcome {
    val outcome = coordinator.disconnectSession(
        expectedSession = request.sessionGeneration?.let(::ModularSessionToken),
        expectedRevision = request.sequence,
    )
    if (outcome != DisconnectOutcome.DISCONNECTED) return outcome
    val state = coordinator.pilotState.value
    if (state.view.connection !is ModularPilotConnection.Closed) return DisconnectOutcome.STALE_REVISION
    stopClosedModeService(state.sequence)
    return DisconnectOutcome.DISCONNECTED
}

/**
 * Applies one quick preset request of a system surface to the stored record version the surface displayed.
 *
 * A request missing the stored revision, session, view revision or target is refused before the library
 * or the session bridge is called, so an old notification cannot apply whatever version is stored now.
 */
internal suspend fun applySurfaceQuickPreset(
    request: ModularPilotActionRequest,
    storedQuickPresets: StoredQuickPresetLibrary,
    service: ModularDeviceService,
    isPhoneLinkBlocked: suspend () -> Boolean = { false },
): ModularPilotStoredPresetResult? {
    val model = request.presetModel ?: return null
    val name = request.presetName ?: return null
    val token = request.sessionGeneration?.let(::ModularSessionToken) ?: return null
    val revision = request.viewRevision ?: return null
    val presetRevision = request.presetRevision ?: return null
    return try {
        val result = storedQuickPresets.apply(service, model, name, presetRevision, token, revision)
        // A preset accepted across the phone-link loss cannot be presented as applied while the live
        // gate blocks control; the same downgrade as the writer and the tile applies.
        val guarded = result.outcome.unconfirmedOnPhoneLinkBlock(isPhoneLinkBlocked())
        if (guarded === result.outcome) result else result.copy(outcome = guarded, presetRevision = 0L)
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
 * [ModularPilotCommandFailure.Unconfirmed] instead of being presented as success.
 */
internal suspend fun applySurfaceSetting(
    request: ModularPilotActionRequest,
    service: ModularDeviceService,
    isPhoneLinkBlocked: suspend () -> Boolean = { false },
): ModularPilotWriteOutcome? {
    val settingId = request.settingId ?: return null
    val value = request.value ?: return null
    val revision = request.viewRevision ?: return null
    val token = request.sessionGeneration?.let(::ModularSessionToken) ?: return null
    val outcome = try {
        service.writeSetting(settingId, value, revision, token).toPilotWriteOutcome()
    } catch (cancellation: CancellationException) {
        throw cancellation
    } catch (_: Exception) {
        null
    } ?: return null
    return outcome.unconfirmedOnPhoneLinkBlock(isPhoneLinkBlocked())
}

/** Whether a preset write outcome counts as accepted; an accepted ACK still waits for fresh state. */
private fun ModularPilotWriteOutcome.isAcceptedBySurface(): Boolean = this is ModularPilotWriteOutcome.Applied ||
    this is ModularPilotWriteOutcome.AlreadyInState ||
    this is ModularPilotWriteOutcome.Accepted
