package io.github.sckrat.openscl4

import io.github.sckrat.openscl4.lib.bindings.LanguageIdentifier
import io.github.sckrat.openscl4.lib.bindings.initNativeI18n
import io.github.sckrat.openscl4.lib.bindings.initNativeLogging

object Native {
    private var isInitialized = false

    @Synchronized
    fun initialize() {
        if (!isInitialized) {
            System.loadLibrary("openscl4_android")
            initNativeLogging()
            isInitialized = true
        }
    }

    private var i18nLanguages: List<LanguageIdentifier>? = null

    @Synchronized
    fun initializeI18n(languageIdentifiers: List<LanguageIdentifier>) {
        if (i18nLanguages == languageIdentifiers) return
        initNativeI18n(languageIdentifiers)
        i18nLanguages = languageIdentifiers
    }
}
