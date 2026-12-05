package com.oppzippy.openscq30.features.modular

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.util.Log
import android.widget.Toast
import com.oppzippy.openscq30.R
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
 * surface bypasses the session owner or starts a second connection. The resulting typed state (Closed,
 * Connecting, Reconnecting or Failed with its typed cause) is published through the shared flow and updates
 * every surface, including the notification the action came from.
 *
 * The receiver is manifest-declared and needs no Hilt superclass: it resolves the application-scoped
 * coordinator and presenter through an entry point, so it also works in a process the system started for the
 * action itself.
 */
class ModularPilotActionReceiver : BroadcastReceiver() {
    companion object {
        const val ACTION_DISCONNECT = "com.oppzippy.openscq30.modular.action.DISCONNECT"
        const val ACTION_RETRY = "com.oppzippy.openscq30.modular.action.RETRY"

        private const val TAG = "ModularPilotAction"

        /** The process-wide scope of an action; the receiver instance itself is short-lived. */
        private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

        /** The explicit disconnect intent of the notification and the widget. */
        fun disconnectIntent(context: Context): Intent = intent(context, ACTION_DISCONNECT)

        /** The retry intent a lost session offers in the notification and the widget. */
        fun retryIntent(context: Context): Intent = intent(context, ACTION_RETRY)

        private fun intent(context: Context, action: String): Intent =
            Intent(context, ModularPilotActionReceiver::class.java).setAction(action)
    }

    @EntryPoint
    @InstallIn(SingletonComponent::class)
    interface ActionEntryPoint {
        fun coordinator(): AutoConnectCoordinator

        fun presenter(): ModularPilotSurfacePresenter
    }

    override fun onReceive(context: Context, intent: Intent) {
        val action = intent.action ?: return
        if (action != ACTION_DISCONNECT && action != ACTION_RETRY) {
            return
        }
        val entryPoint = EntryPointAccessors.fromApplication(
            context.applicationContext,
            ActionEntryPoint::class.java,
        )
        // The surfaces have to keep following the session this action starts or ends.
        entryPoint.presenter().ensureStarted()
        val coordinator = entryPoint.coordinator()
        val pendingResult = goAsync()
        val applicationContext = context.applicationContext
        scope.launch {
            try {
                when (action) {
                    ACTION_DISCONNECT -> coordinator.disconnectSession()
                    ACTION_RETRY -> coordinator.requestSessionOpen()
                }
            } catch (failure: Exception) {
                Log.w(TAG, "the pilot action $action failed", failure)
                Toast.makeText(applicationContext, R.string.modular_pilot_action_failed, Toast.LENGTH_SHORT)
                    .show()
            } finally {
                pendingResult.finish()
            }
        }
    }
}
