package com.oppzippy.openscq30.features.modular

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.util.Log
import com.oppzippy.openscq30.features.autoconnect.AutoConnectCoordinator
import dagger.hilt.EntryPoint
import dagger.hilt.InstallIn
import dagger.hilt.android.EntryPointAccessors
import dagger.hilt.components.SingletonComponent
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch

/**
 * The explicit actions of the pilot's system surfaces.
 *
 * The notification and the settings widget send their Disconnect and Retry actions here; the receiver hands
 * them to [AutoConnectCoordinator], the single owner of opening and reconnecting the pilot session. Each
 * request carries the surface revision and session it was built from, the process identity and its own
 * intent data URI, so a PendingIntent of a replaced revision cannot inherit the extras of a newer one. The
 * handler rejects a request of a replaced or previous-process revision before it enters the queue, and the
 * coordinator re-checks the revision when it processes the queued action. The action runs inside a bounded
 * broadcast budget, and the resulting typed state is published through the shared flow.
 */
class ModularPilotActionReceiver : BroadcastReceiver() {
    @EntryPoint
    @InstallIn(SingletonComponent::class)
    interface ActionEntryPoint {
        fun coordinator(): AutoConnectCoordinator

        fun presenter(): ModularPilotSurfacePresenter
    }

    companion object {
        private const val TAG = "ModularPilotAction"

        /** The process-wide scope of an action; the receiver instance itself is short-lived. */
        private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

        /** The explicit disconnect intent of the notification and the widget. */
        fun disconnectIntent(context: Context, sequence: Long, sessionGeneration: Long? = null): Intent =
            intent(context, ModularPilotAction.DISCONNECT, sequence, sessionGeneration)

        /** The retry intent a lost session offers in the notification and the widget. */
        fun retryIntent(context: Context, sequence: Long, sessionGeneration: Long? = null): Intent =
            intent(context, ModularPilotAction.RETRY, sequence, sessionGeneration)

        private fun intent(
            context: Context,
            action: ModularPilotAction,
            sequence: Long,
            sessionGeneration: Long?,
        ): Intent {
            val request = ModularPilotActionRequest(
                action = action,
                sequence = sequence,
                processId = ModularPilotProcess.id,
                sessionGeneration = sessionGeneration,
            )
            return Intent(context, ModularPilotActionReceiver::class.java).apply {
                // PendingIntent equality ignores extras: the data URI makes every revision's action a
                // distinct intent, so an old notification keeps the request it was built for.
                data = Uri.parse(request.identityKey())
                putExtra(ModularPilotActionRequest.EXTRA_ACTION, action.name)
                putExtra(ModularPilotActionRequest.EXTRA_SEQUENCE, request.sequence)
                putExtra(ModularPilotActionRequest.EXTRA_PROCESS_ID, request.processId)
                putExtra(
                    ModularPilotActionRequest.EXTRA_SESSION_GENERATION,
                    request.sessionGeneration ?: ModularPilotActionRequest.NO_SESSION_GENERATION,
                )
            }
        }
    }

    override fun onReceive(context: Context, intent: Intent) {
        val generation = intent.getLongExtra(
            ModularPilotActionRequest.EXTRA_SESSION_GENERATION,
            ModularPilotActionRequest.NO_SESSION_GENERATION,
        )
        val request = ModularPilotActionRequest.fromExtras(
            action = intent.getStringExtra(ModularPilotActionRequest.EXTRA_ACTION),
            sequence = intent.getLongExtra(ModularPilotActionRequest.EXTRA_SEQUENCE, Long.MIN_VALUE)
                .takeUnless { it == Long.MIN_VALUE },
            processId = intent.getStringExtra(ModularPilotActionRequest.EXTRA_PROCESS_ID),
            sessionGeneration = generation,
        ) ?: return
        val entryPoint = EntryPointAccessors.fromApplication(
            context.applicationContext,
            ActionEntryPoint::class.java,
        )
        // The surfaces have to keep following the session this action starts or ends.
        entryPoint.presenter().ensureStarted()
        val coordinator = entryPoint.coordinator()
        val handler = ModularPilotActionHandler(
            currentSequence = { coordinator.pilotState.value.sequence },
            processId = ModularPilotProcess.id,
            disconnect = { action ->
                coordinator.disconnectSession(
                    expectedSession = action.sessionGeneration?.let(::ModularSessionToken),
                    expectedRevision = action.sequence,
                )
            },
            retry = { action -> coordinator.requestSessionOpen(expectedRevision = action.sequence) },
        )
        val pendingResult = goAsync()
        scope.launch {
            try {
                when (val result = handler.handle(request)) {
                    is ModularPilotActionHandler.Result.Accepted -> Unit

                    is ModularPilotActionHandler.Result.Ignored ->
                        Log.i(TAG, "ignored a stale pilot action: ${result.reason}")

                    is ModularPilotActionHandler.Result.TimedOut ->
                        Log.w(TAG, "the pilot action ${request.action} exceeded its broadcast budget")
                }
            } finally {
                pendingResult.finish()
            }
        }
    }
}
