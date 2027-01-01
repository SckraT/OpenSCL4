package io.github.sckrat.openscl4.ui.sound

import android.app.Application
import android.content.ClipData
import android.content.ClipboardManager
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.test.core.app.ApplicationProvider
import io.github.sckrat.openscl4.R
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [33], application = Application::class, qualifiers = "en")
class ProfileExportRobolectricTest {
    @get:Rule
    val compose = createComposeRule()

    @Test
    fun paddedSavedProfileShowsItsBoundariesAndRemainsSelectable() {
        val name = "Мой профиль\u0085"
        var selected = false
        compose.setContent {
            SavedProfileRow(
                label = name,
                inEffect = false,
                curve = null,
                equalizer = null,
                applyEqualizerProfile = { selected = true },
                onShare = null,
                onDelete = {},
            )
        }
        compose.onNodeWithText("“$name”").performClick()
        compose.runOnIdle { assertTrue(selected) }
    }

    @Test
    fun ambiguousNamesBlockSharingSavingAndCopyingUntilSelectionChanges() {
        val app = ApplicationProvider.getApplicationContext<Application>()
        val clipboard = requireNotNull(app.getSystemService(ClipboardManager::class.java))
        clipboard.setPrimaryClip(ClipData.newPlainText("test", "original"))
        val names = listOf("Дом", " Дом ", "Офис")
        val profiles = names.associateWith { TransferProfile(it, List(8) { 0.0 }) }
        compose.setContent {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                ProfileTransferSection(names, profiles, null, onImport = { Result.success(Unit) })
            }
        }

        fun text(id: Int) = compose.onNodeWithText(app.getString(id))
        fun copied() = clipboard.primaryClip?.getItemAt(0)?.text?.toString()

        text(R.string.sound_profile_transfer_title).performClick()
        text(R.string.sound_profile_select_all).performScrollTo().performClick()
        compose.onNodeWithText("“ Дом ”").assertIsOn()
        val buttons = listOf(
            R.string.sound_profile_share,
            R.string.sound_profile_save_file,
            R.string.sound_profile_copy,
        )
        buttons.forEach { text(it).assertIsNotEnabled() }
        val warning = "If names differ only by surrounding spaces, select one profile at a time. Skip unnamed profiles."
        compose.onNodeWithText(warning).assertExists()
        assertEquals("original", copied())

        compose.onNodeWithText("Дом").performScrollTo().performClick()
        buttons.forEach { text(it).assertIsEnabled() }
        compose.onNodeWithText(warning).assertDoesNotExist()
        text(R.string.sound_profile_copy).performScrollTo().performClick()
        assertEquals(listOf(" Дом ", "Офис"), parseProfiles(requireNotNull(copied()))?.map { it.name })
        compose.onNodeWithText("Офис").performScrollTo().performClick()
        text(R.string.sound_profile_copy).performScrollTo().performClick()
        assertEquals(listOf(profiles.getValue(" Дом ")), parseProfiles(requireNotNull(copied())))
        compose.onNodeWithText("“ Дом ”").performScrollTo().performClick()
        buttons.forEach { text(it).assertIsNotEnabled() }
    }
}
