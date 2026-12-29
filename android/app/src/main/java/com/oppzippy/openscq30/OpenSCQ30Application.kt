package com.oppzippy.openscq30

import android.app.Application
import com.oppzippy.openscq30.features.autoconnect.startAutoConnectServiceIfEnabled
import com.oppzippy.openscq30.features.migration.LegacyProfileMigration
import com.oppzippy.openscq30.features.modular.ModularPilotSurfacePresenter
import com.oppzippy.openscq30.features.preferences.Preferences
import com.oppzippy.openscq30.lib.bindings.LanguageIdentifier
import dagger.hilt.android.HiltAndroidApp
import javax.inject.Inject

@HiltAndroidApp
class OpenSCQ30Application : Application() {

    @Inject
    lateinit var preferences: Preferences

    @Inject
    lateinit var modularPilotSurfacePresenter: ModularPilotSurfacePresenter

    @Inject
    lateinit var legacyProfileMigration: LegacyProfileMigration

    init {
        Native.initialize()
    }

    override fun onCreate() {
        super.onCreate()
        initializeI18n()
        // The first launch after the update imports the 1.x profiles and quick
        // presets; the retained snapshot and the versioned store make a repeated
        // start an idempotent activation of the same data.
        legacyProfileMigration.start()
        // The pilot's notification, widget and tile follow the shared session state even when no pilot
        // screen was opened yet, for example after an allowed OS event opened the session.
        modularPilotSurfacePresenter.ensureStarted()
        startAutoConnectServiceIfEnabled(this, preferences)
    }

    private fun initializeI18n() {
        val locales = resources.configuration.locales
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
    }
}
