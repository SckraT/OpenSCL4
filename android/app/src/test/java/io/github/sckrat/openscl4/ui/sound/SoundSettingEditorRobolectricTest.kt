package io.github.sckrat.openscl4.ui.sound

import android.app.Application
import android.content.res.Configuration
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import io.github.sckrat.openscl4.Native
import io.github.sckrat.openscl4.lib.bindings.LanguageIdentifier
import io.github.sckrat.openscl4.lib.wrapper.Setting
import java.util.Locale
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [33], application = Application::class)
class SoundSettingEditorRobolectricTest {
    @get:Rule
    val compose = createComposeRule()

    @Test
    fun anUnknownInformationRowKeepsItsPublishedText() {
        compose.setContent {
            SoundSettingEditor("futureReadout", Setting.InformationSetting("raw", "Saved reading"), {})
        }
        compose.onNodeWithText("futureReadout").assertExists()
        compose.onNodeWithText("Saved reading").assertExists()
    }

    @Test
    fun anUnrecognizedInformationValueKeepsThePublishedFormatting() {
        compose.setContent {
            SoundSettingEditor("windNoiseDetected", Setting.InformationSetting("future", "Saved reading"), {})
        }
        compose.onNodeWithText("Saved reading").assertExists()
    }

    @Test
    fun windDetectionFollowsLanguageChangesWithoutANewSnapshot() {
        val cached = Setting.InformationSetting("false", "No")
        var language by mutableStateOf("en")
        fun select(tag: String) {
            Native.initializeI18n(listOf(LanguageIdentifier(tag, null, null, emptyList())))
            language = tag
        }

        try {
            select("en")
            compose.setContent {
                val configuration = Configuration(LocalConfiguration.current).apply {
                    setLocale(Locale.forLanguageTag(language))
                }
                CompositionLocalProvider(LocalConfiguration provides configuration) {
                    SoundSettingEditor("windNoiseDetected", cached, {})
                }
            }
            compose.onNodeWithText("No").assertExists()
            compose.runOnIdle { select("ru") }
            compose.onNodeWithText("Нет").assertExists()
            compose.onNodeWithText("Обнаружен шум ветра").assertExists()
            compose.runOnIdle { select("en") }
            compose.onNodeWithText("No").assertExists()
            compose.onNodeWithText("Wind Noise Detected").assertExists()
        } finally {
            select("en")
        }
    }
}
