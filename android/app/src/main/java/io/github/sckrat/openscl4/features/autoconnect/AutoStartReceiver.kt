package io.github.sckrat.openscl4.features.autoconnect

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import dagger.hilt.EntryPoint
import dagger.hilt.InstallIn
import dagger.hilt.android.EntryPointAccessors
import dagger.hilt.components.SingletonComponent
import io.github.sckrat.openscl4.features.preferences.Preferences

/**
 * Starts the autoconnect service when the device boots and when the package is replaced, and re-registers companion
 * presence observation, which does not survive either event.
 *
 * The immediate start is best effort: a refused start is logged, and presence observation still wakes autoconnect
 * when the paired device appears.
 */
class AutoStartReceiver : BroadcastReceiver() {
    companion object {
        /** The actions this receiver handles, matching its intent filter in `AndroidManifest.xml`. */
        internal val HANDLED_ACTIONS = setOf(Intent.ACTION_BOOT_COMPLETED, Intent.ACTION_MY_PACKAGE_REPLACED)
    }

    @EntryPoint
    @InstallIn(SingletonComponent::class)
    interface AutoStartHiltEntryPoint {
        fun preferences(): Preferences
    }

    override fun onReceive(context: Context?, intent: Intent?) {
        if (context == null) return
        val applicationContext = context.applicationContext
        val preferences = EntryPointAccessors
            .fromApplication<AutoStartHiltEntryPoint>(applicationContext)
            .preferences()
        handleAutoStart(applicationContext, intent?.action, preferences)
    }
}

/**
 * The testable body of [AutoStartReceiver]: starts the autoconnect service on boot and after a
 * package replacement, re-registers companion presence when autoconnect is on, and leaves every
 * other action alone. The notification-permission gate lives in [startAutoConnectServiceIfEnabled].
 */
internal fun handleAutoStart(context: Context, action: String?, preferences: Preferences) {
    if (action !in AutoStartReceiver.HANDLED_ACTIONS) return
    val applicationContext = context.applicationContext
    if (preferences.autoConnect) {
        // The previous registrations did not survive this event.
        observeCompanionPresenceForAutoconnect(applicationContext)
    }
    startAutoConnectServiceIfEnabled(applicationContext, preferences)
}
