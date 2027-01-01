package io.github.sckrat.openscl4

import android.app.Application
import android.content.res.Configuration
import android.os.LocaleList
import androidx.work.Configuration as WorkConfiguration
import dagger.hilt.android.HiltAndroidApp
import io.github.sckrat.openscl4.features.autoconnect.startAutoConnectServiceIfEnabled
import io.github.sckrat.openscl4.features.migration.LegacyProfileMigration
import io.github.sckrat.openscl4.features.modular.DeviceSurfacePresenter
import io.github.sckrat.openscl4.features.modular.ModularDeviceNotification
import io.github.sckrat.openscl4.features.preferences.Preferences
import io.github.sckrat.openscl4.features.statusnotification.SystemNotificationChannels
import io.github.sckrat.openscl4.lib.bindings.LanguageIdentifier
import io.github.sckrat.openscl4.widget.SettingWidgetWorkerFactory
import io.github.sckrat.openscl4.widget.recoverWidgetInitializations
import javax.inject.Inject

// Restored work can refer to a worker from a skipped release.
internal fun widgetWorkConfiguration(): WorkConfiguration =
    WorkConfiguration.Builder().setWorkerFactory(SettingWidgetWorkerFactory()).build()

@HiltAndroidApp
class OpenSCL4Application :
    Application(),
    WorkConfiguration.Provider {
    override val workManagerConfiguration: WorkConfiguration
        get() = widgetWorkConfiguration()

    @Inject
    lateinit var preferences: Preferences

    @Inject
    lateinit var deviceSurfacePresenter: DeviceSurfacePresenter

    @Inject
    lateinit var legacyProfileMigration: LegacyProfileMigration

    private var appliedLocales: LocaleList? = null

    init {
        Native.initialize()
    }

    override fun onCreate() {
        super.onCreate()
        applyLocalization(resources.configuration.locales)
        // The first launch after the update imports the 1.x profiles and quick
        // presets; the retained snapshot and the versioned store make a repeated
        // start an idempotent activation of the same data.
        legacyProfileMigration.start()
        // The notification, widget and tile follow the shared session state even when no device
        // screen was opened yet, for example after an allowed OS event opened the session.
        deviceSurfacePresenter.ensureStarted()
        recoverWidgetInitializations(this)
        startAutoConnectServiceIfEnabled(this, preferences)
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        if (newConfig.locales != appliedLocales) {
            applyLocalization(newConfig.locales)
            deviceSurfacePresenter.refresh()
        }
    }

    private fun applyLocalization(locales: LocaleList) {
        val languageIdentifiers = (0..<locales.size()).map { i ->
            val locale = locales[i]
            LanguageIdentifier(
                language = locale.language,
                script = locale.script.ifEmpty { null },
                region = locale.country.ifEmpty { null },
                variants = if (locale.variant.isEmpty()) emptyList() else listOf(locale.variant),
            )
        }
        Native.initializeI18n(languageIdentifiers)
        appliedLocales = locales
        ModularDeviceNotification.ensureChannel(this, createIfMissing = false)
        SystemNotificationChannels.ensureAutoConnect(this, createIfMissing = false)
    }
}
