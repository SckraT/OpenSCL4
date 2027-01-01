package io.github.sckrat.openscl4

import android.content.Intent
import android.content.res.Configuration
import android.content.res.Resources
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.widget.Toast
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.appcompat.app.AppCompatActivity
import androidx.lifecycle.lifecycleScope
import dagger.hilt.android.AndroidEntryPoint
import io.github.sckrat.openscl4.features.autoconnect.startAutoConnectServiceIfEnabled
import io.github.sckrat.openscl4.features.autoconnect.turnOffAutoConnectWithoutNotifications
import io.github.sckrat.openscl4.features.preferences.Preferences
import io.github.sckrat.openscl4.ui.AppRoot
import io.github.sckrat.openscl4.ui.theme.ThemeType
import javax.inject.Inject
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch

@AndroidEntryPoint
class MainActivity : AppCompatActivity() {
    companion object {
        // HACK: On android versions <33, CompanionDeviceManager.Callback lacks onAssociationCreated, so we rely on
        // onActivityResult. The problem is, I'm not sure the proper way of passing data to the activity from
        // onDeviceFound, so we set this global callback as a workaround.
        var onPaired: (() -> Unit)? = null
    }

    @Inject
    lateinit var preferences: Preferences

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()

        lifecycleScope.launch {
            // Update status bar color when we change the theme via in app settings
            preferences.themeFlow.collectLatest { theme ->
                val detectDarkMode = { resources: Resources ->
                    when (theme) {
                        null -> (resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) ==
                            Configuration.UI_MODE_NIGHT_YES

                        ThemeType.Light -> false

                        ThemeType.Dark -> true
                    }
                }
                enableEdgeToEdge(
                    statusBarStyle = SystemBarStyle.auto(
                        Color.TRANSPARENT,
                        Color.TRANSPARENT,
                        detectDarkMode,
                    ),
                    navigationBarStyle = SystemBarStyle.auto(
                        // from the default value for enableEdgeToEdge
                        Color.argb(0xe6, 0xFF, 0xFF, 0xFF),
                        Color.argb(0x80, 0x1b, 0x1b, 0x1b),
                        detectDarkMode,
                    ),
                )
            }
        }
        setContent {
            AppRoot()
        }
    }

    override fun onResume() {
        super.onResume()
        if (turnOffAutoConnectWithoutNotifications(applicationContext, preferences)) {
            Toast.makeText(this, R.string.auto_connect_turned_off_without_notifications, Toast.LENGTH_LONG).show()
        }
        // Retries a start that Android refused while the process was in the background; the surviving process does
        // not run OpenSCL4Application.onCreate again when the app is reopened.
        startAutoConnectServiceIfEnabled(applicationContext, preferences)
    }

    @Deprecated(
        "Deprecated in Java",
        ReplaceWith(
            "super.onActivityResult(requestCode, resultCode, data)",
            "androidx.activity.ComponentActivity",
        ),
    )
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        // only used when CompanionDeviceManager.Callback::onAssociationCreated isn't supported
        if (requestCode == 0 && resultCode == RESULT_OK && data != null &&
            Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU
        ) {
            lifecycleScope.launch {
                onPaired?.let { it() }
            }
        }
    }
}
