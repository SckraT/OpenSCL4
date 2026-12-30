package com.oppzippy.openscq30

import android.app.Application
import android.content.res.Configuration
import android.os.LocaleList
import androidx.work.Configuration as WorkConfiguration
import com.oppzippy.openscq30.features.autoconnect.startAutoConnectServiceIfEnabled
import com.oppzippy.openscq30.features.migration.LegacyProfileMigration
import com.oppzippy.openscq30.features.modular.ModularDeviceNotification
import com.oppzippy.openscq30.features.modular.ModularPilotSurfacePresenter
import com.oppzippy.openscq30.features.preferences.Preferences
import com.oppzippy.openscq30.features.statusnotification.SystemNotificationChannels
import com.oppzippy.openscq30.lib.bindings.LanguageIdentifier
import com.oppzippy.openscq30.widget.SettingWidgetWorkerFactory
import com.oppzippy.openscq30.widget.recoverWidgetInitializations
import dagger.hilt.android.HiltAndroidApp
import javax.inject.Inject

@HiltAndroidApp
class OpenSCQ30Application :
    Application(),
    WorkConfiguration.Provider {
    // The persisted WorkManager class name may belong to a skipped release.
    override val workManagerConfiguration: WorkConfiguration
        get() = WorkConfiguration.Builder().setWorkerFactory(SettingWidgetWorkerFactory()).build()

    @Inject
    lateinit var preferences: Preferences

    @Inject
    lateinit var modularPilotSurfacePresenter: ModularPilotSurfacePresenter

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
        // The pilot's notification, widget and tile follow the shared session state even when no pilot
        // screen was opened yet, for example after an allowed OS event opened the session.
        modularPilotSurfacePresenter.ensureStarted()
        recoverWidgetInitializations(this)
        startAutoConnectServiceIfEnabled(this, preferences)
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        if (newConfig.locales != appliedLocales) {
            applyLocalization(newConfig.locales)
            modularPilotSurfacePresenter.refresh()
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
