package io.github.sckrat.openscl4.ui

import android.app.Application
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isDialog
import androidx.compose.ui.test.isToggleable
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.test.core.app.ApplicationProvider
import io.github.sckrat.openscl4.R
import io.github.sckrat.openscl4.lib.wrapper.QuickPreset
import io.github.sckrat.openscl4.lib.wrapper.QuickPresetField
import io.github.sckrat.openscl4.lib.wrapper.Value
import io.github.sckrat.openscl4.ui.sound.SoundPresetEditorPage
import io.github.sckrat.openscl4.ui.sound.SoundPresetsPage
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [33], application = Application::class)
class StoredPresetSelectionRobolectricTest {
    @get:Rule
    val compose = createComposeRule()

    private val shown = QuickPreset(
        "Travel",
        listOf(QuickPresetField("ambientSoundMode", Value.StringValue("Normal"), true)),
        revision = 7L,
    )

    @Test
    fun confirmationRetainsTheRecordAndConnectionThatOpenedTheDialog() {
        val app = ApplicationProvider.getApplicationContext<Application>()
        val first = ModularStoredPresetsUiState(model = "A3954", presets = listOf(shown), generation = 1L)
        val state = mutableStateOf(first)
        val requests = mutableListOf<ModularStoredPresetActionTarget>()
        compose.setContent {
            val displayed = state.value
            SoundPresetsPage(
                quickPresets = displayed.presets,
                settings = emptyList(),
                lastAppliedName = null,
                onApplyStoredQuickPreset = {},
                onSaveQuickPreset = {},
                onEdit = {},
                onDeleteQuickPreset = { requests += requireNotNull(displayed.storedPresetTarget(it)) },
            )
        }
        compose.onNodeWithContentDescription(app.getString(R.string.sound_preset_more, shown.name))
            .performScrollTo().performClick()
        val delete = app.getString(R.string.delete)
        compose.onNodeWithText(delete).performClick()
        compose.onNodeWithText(app.getString(R.string.sound_preset_delete_title)).assertExists()
        state.value = first.copy(presets = listOf(shown.copy(revision = 8L)), generation = 2L)
        compose.waitForIdle()
        compose.onNode(hasText(delete) and hasAnyAncestor(isDialog())).performClick()

        assertEquals(first.storedPresetTarget(shown), requests.single())
        assertEquals(false, state.value.admitsStoredPresetTarget(requests.single()))
    }

    @Test
    fun aFieldClickCarriesTheRecordThatTheEditorShows() {
        val requests = mutableListOf<Triple<QuickPreset, String, Boolean>>()
        compose.setContent {
            SoundPresetEditorPage(
                quickPreset = shown,
                settings = emptyMap(),
                onSetQuickPresetFieldEnabled = { preset, field, enabled -> requests += Triple(preset, field, enabled) },
                onSaveQuickPreset = {},
            )
        }
        compose.onNode(isToggleable()).performScrollTo().performClick()
        assertEquals(Triple(shown, "ambientSoundMode", false), requests.single())
    }
}
