package com.oppzippy.openscq30

import com.oppzippy.openscq30.lib.bindings.LanguageIdentifier
import com.oppzippy.openscq30.lib.bindings.initNativeI18n
import com.oppzippy.openscq30.lib.bindings.initNativeLogging

object Native {
    private var isInitialized = false

    @Synchronized
    fun initialize() {
        if (!isInitialized) {
            System.loadLibrary("openscq30_android")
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
