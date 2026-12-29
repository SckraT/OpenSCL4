package com.oppzippy.openscq30

import com.oppzippy.openscq30.lib.bindings.LanguageIdentifier
import com.oppzippy.openscq30.lib.bindings.translateSettingId
import org.junit.Assert.assertEquals
import org.junit.Test

class NativeI18nTest {
    @Test
    fun featuredSettingLabelsFollowLanguageChangesInTheSameProcess() {
        val english = listOf(LanguageIdentifier("en", null, null, emptyList()))
        val russian = listOf(LanguageIdentifier("ru", null, null, emptyList()))

        try {
            Native.initializeI18n(english)
            assertEquals("Battery Level (Left)", translateSettingId("batteryLevelLeft"))
            Native.initializeI18n(russian)
            assertEquals("Уровень заряда (левый)", translateSettingId("batteryLevelLeft"))
        } finally {
            Native.initializeI18n(english)
        }
        assertEquals("Battery Level (Left)", translateSettingId("batteryLevelLeft"))
    }
}
