package io.github.sckrat.openscl4.ui.settings

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.util.Log
import android.widget.Toast
import androidx.core.content.getSystemService
import androidx.lifecycle.ViewModel
import dagger.hilt.android.lifecycle.HiltViewModel
import dagger.hilt.android.qualifiers.ApplicationContext
import io.github.sckrat.openscl4.R
import io.github.sckrat.openscl4.features.autoconnect.canEnableAutoConnect
import io.github.sckrat.openscl4.features.autoconnect.observeCompanionPresenceForAutoconnect
import io.github.sckrat.openscl4.features.autoconnect.startAutoConnectServiceIfEnabled
import io.github.sckrat.openscl4.features.autoconnect.stopAutoConnectService
import io.github.sckrat.openscl4.features.battery.SystemBatteryMode
import io.github.sckrat.openscl4.features.preferences.EarbudsColor
import io.github.sckrat.openscl4.features.preferences.Preferences
import io.github.sckrat.openscl4.features.preferences.SoundModesView
import io.github.sckrat.openscl4.ui.theme.ThemeType
import io.github.sckrat.openscl4.ui.utils.ToastHandler
import javax.inject.Inject

@HiltViewModel
class SettingsViewModel @Inject constructor(
    @ApplicationContext private val context: Context,
    private val preferences: Preferences,
    private val toastHandler: ToastHandler,
) : ViewModel() {
    companion object {
        private const val TAG = "SettingsViewModel"
    }

    val autoConnect = preferences.autoConnectFlow
    val theme = preferences.themeFlow
    val dynamicColorEnabled = preferences.dynamicColorFlow
    val earbudsColor = preferences.earbudsColorFlow
    val soundModesView = preferences.soundModesViewFlow
    val showOneEarbudBadge = preferences.oneEarbudBadgeFlow
    val systemBatteryMode = preferences.systemBatteryModeFlow

    fun setAutoConnect(value: Boolean) {
        if (value && !canEnableAutoConnect(context)) {
            // The autoconnect service is a foreground service, and without the permission its notification would be
            // hidden, so the switch would promise background work the user cannot see or stop.
            toastHandler.add(R.string.auto_connect_requires_notifications, Toast.LENGTH_LONG)
            return
        }
        preferences.autoConnect = value
        if (value) {
            observeCompanionPresenceForAutoconnect(context)
            startAutoConnectServiceIfEnabled(context, preferences)
        } else {
            stopAutoConnectService(context)
        }
    }

    fun setTheme(theme: ThemeType?) {
        preferences.theme = theme
    }

    fun setDynamicColor(enabled: Boolean) {
        preferences.dynamicColor = enabled
    }

    fun setEarbudsColor(color: EarbudsColor?) {
        preferences.earbudsColor = color
    }

    fun setSoundModesView(view: SoundModesView) {
        preferences.soundModesView = view
    }

    fun setShowOneEarbudBadge(show: Boolean) {
        preferences.showOneEarbudBadge = show
    }

    fun setSystemBatteryMode(mode: SystemBatteryMode) {
        preferences.systemBatteryMode = mode
    }

    fun copyLogs() {
        Log.i(TAG, "exporting logs")
        val process = try {
            // logs get spammed with View : setRequestedFrameRate 60 times a second, so filter that out
            Runtime.getRuntime().exec(arrayOf("logcat", "-d", "-t", "200", "View:S"))
        } catch (ex: Exception) {
            toastHandler.add("Failed to execute logcat: ${ex.message}", Toast.LENGTH_SHORT)
            Log.e(TAG, "Failed to execute logcat", ex)
            return
        }
        val logs = process.inputStream.bufferedReader().use { reader ->
            reader.useLines { lines -> lines.joinToString("\n") }
        }

        val clipboardManager = context.getSystemService<ClipboardManager>()
        if (clipboardManager != null) {
            clipboardManager.setPrimaryClip(ClipData.newPlainText("OpenSCL4 logs", logs))
        } else {
            toastHandler.add("Failed to get clipboard manager", Toast.LENGTH_SHORT)
        }
    }

    fun copyLogsUnfiltered() {
        Log.i(TAG, "exporting logs (unfiltered)")
        val process = try {
            // -d: print logs and exit without blocking
            // -t: limit number of lines to print
            Runtime.getRuntime().exec(arrayOf("logcat", "-d", "-t", "4000"))
        } catch (ex: Exception) {
            toastHandler.add("Failed to execute logcat: ${ex.message}", Toast.LENGTH_SHORT)
            Log.e(TAG, "Failed to execute logcat", ex)
            return
        }
        val logs = process.inputStream.bufferedReader().use { reader ->
            reader.useLines { lines -> lines.joinToString("\n") }
        }

        val clipboardManager = context.getSystemService<ClipboardManager>()
        if (clipboardManager != null) {
            clipboardManager.setPrimaryClip(ClipData.newPlainText("OpenSCL4 logs", logs))
        } else {
            toastHandler.add("Failed to get clipboard manager", Toast.LENGTH_SHORT)
        }
    }
}
