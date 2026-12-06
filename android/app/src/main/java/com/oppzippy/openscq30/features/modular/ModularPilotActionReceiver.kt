package com.oppzippy.openscq30.features.modular

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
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
 * them to [AutoConnectCoordinator], the single owner of opening and reconnecting the pilot session, so no
 * surface bypasses the session owner or starts a second connection. The request carries the surface
 * revision and the process identity it was built for: an action of a replaced session or of a previous
 * process is ignored instead of closing or replacing the current session. The action runs inside a bounded
 * broadcast budget, and the resulting typed state (Closed, Connecting, Reconnecting or Failed with its typed
 * cause) is published through the shared flow and updates every surface.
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
        fun disconnectIntent(context: Context, sequence: Long): Intent =
            intent(context, ModularPilotAction.DISCONNECT, sequence)

        /** The retry intent a lost session offers in the notification and the widget. */
        fun retryIntent(context: Context, sequence: Long): Intent = intent(context, ModularPilotAction.RETRY, sequence)

        private fun intent(context: Context, action: ModularPilotAction, sequence: Long): Intent =
            Intent(context, ModularPilotActionReceiver::class.java).apply {
                putExtra(ModularPilotActionRequest.EXTRA_ACTION, action.name)
                putExtra(ModularPilotActionRequest.EXTRA_SEQUENCE, sequence)
                putExtra(ModularPilotActionRequest.EXTRA_PROCESS_ID, ModularPilotProcess.id)
            }
    }

    override fun onReceive(context: Context, intent: Intent) {
        val request = ModularPilotActionRequest.fromExtras(
            action = intent.getStringExtra(ModularPilotActionRequest.EXTRA_ACTION),
            sequence = intent.getLongExtra(ModularPilotActionRequest.EXTRA_SEQUENCE, Long.MIN_VALUE)
                .takeUnless { it == Long.MIN_VALUE },
            processId = intent.getStringExtra(ModularPilotActionRequest.EXTRA_PROCESS_ID),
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
            disconnect = { coordinator.disconnectSession() },
            retry = { coordinator.requestSessionOpen() },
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
