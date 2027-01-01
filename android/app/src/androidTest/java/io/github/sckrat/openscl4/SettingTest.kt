package io.github.sckrat.openscl4

import android.content.ClipData
import android.content.ClipboardManager
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsNotSelected
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isDialog
import androidx.compose.ui.test.isEnabled
import androidx.compose.ui.test.isSelectable
import androidx.compose.ui.test.isToggleable
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextClearance
import androidx.compose.ui.test.performTextInput
import androidx.core.content.getSystemService
import dagger.hilt.android.testing.HiltAndroidTest
import io.github.sckrat.openscl4.actions.addAndConnectToDemoDevice
import io.github.sckrat.openscl4.features.preferences.SoundModesView
import io.github.sckrat.openscl4.lib.bindings.translateDeviceModel
import io.github.sckrat.openscl4.lib.bindings.translateSettingId
import org.junit.Assert.assertTrue
import org.junit.Test

@HiltAndroidTest
class SettingTest : AppRootTestBase() {
    private fun connectDemo() {
        composeRule.runOnIdle { composeRule.activity.preferences.soundModesView = SoundModesView.Tiles }
        addAndConnectToDemoDevice(composeRule, translateDeviceModel("SoundcoreA3954"))
        composeRule.waitUntil(uiTimeoutMillis(10_000)) {
            composeRule.onAllNodesWithContentDescription(getString(R.string.sound_overview_device_actions))
                .fetchSemanticsNodes().isNotEmpty()
        }
        waitForNode(hasText(getString(R.string.equalizer)))
    }

    private fun waitForNode(matcher: SemanticsMatcher) {
        composeRule.waitUntil(uiTimeoutMillis()) { composeRule.onAllNodes(matcher).fetchSemanticsNodes().isNotEmpty() }
    }

    private fun waitForSelected(text: String) = waitForNode(
        hasText(text) and SemanticsMatcher.expectValue(SemanticsProperties.Selected, true),
    )

    private fun waitForToggle(text: String, checked: Boolean) = waitForNode(
        hasText(text) and SemanticsMatcher.expectValue(
            SemanticsProperties.ToggleableState,
            if (checked) ToggleableState.On else ToggleableState.Off,
        ),
    )

    private fun openEqualizer() {
        composeRule.onNodeWithText(getString(R.string.equalizer)).performScrollTo().performClick()
    }

    private fun openSavedProfiles() {
        composeRule.onNodeWithContentDescription(getString(R.string.sound_overview_device_actions)).performClick()
        composeRule.onNodeWithText(getString(R.string.sound_profile_saved_profiles)).performClick()
        waitForNode(hasText(getString(R.string.sound_profile_save)))
    }

    private fun openProfileTransfer() {
        composeRule.onNodeWithText(getString(R.string.sound_profile_transfer_title)).performScrollTo().performClick()
        waitForNode(hasText(getString(R.string.sound_profile_paste)))
    }

    private fun openAllSettingsGroup(title: String) {
        composeRule.onNodeWithText(getString(R.string.sound_overview_all_settings)).performScrollTo().performClick()
        waitForNode(hasText(title) and hasClickAction())
        composeRule.onNode(hasText(title) and hasClickAction()).performScrollTo().performClick()
    }

    private fun saveEqualizerProfile(name: String) {
        composeRule.onNodeWithText(getString(R.string.sound_profile_save)).performScrollTo().performClick()
        composeRule.onNodeWithText(getString(R.string.name)).performTextInput(name)
        composeRule.onNodeWithText(getString(R.string.sound_profile_save_short)).performClick()
        val replace = composeRule.onAllNodes(hasText(getString(R.string.sound_profile_replace)) and hasClickAction())
        if (replace.fetchSemanticsNodes().isNotEmpty()) replace[0].performClick()
        // the profile shows up before the device has answered the save, which keeps the list locked until it does
        waitForNode(hasText(name) and hasClickAction() and isEnabled())
        composeRule.onNodeWithText(name).performScrollTo().assertExists()
    }

    private fun deleteEqualizerProfile(name: String) {
        // the saved profiles stay locked while the device confirms the profile that was just applied
        val menu = hasContentDescription(getString(R.string.sound_profile_more_named, name)) and isEnabled()
        waitForNode(menu)
        composeRule.onNode(menu).performScrollTo().performClick()
        composeRule.onNodeWithText(getString(R.string.delete)).performClick()
        composeRule.onNode(hasText(getString(R.string.delete)) and hasAnyAncestor(isDialog())).performClick()
        composeRule.waitUntil(uiTimeoutMillis()) {
            composeRule.onAllNodes(hasText(name)).fetchSemanticsNodes().isEmpty()
        }
        composeRule.onNodeWithText(name).assertDoesNotExist()
    }

    @Test
    fun windNoiseSuppressionUsesTheConfirmedValue() {
        connectDemo()
        composeRule.onNodeWithText(getString(R.string.sound_overview_customize)).performScrollTo().performClick()
        composeRule.onNodeWithText("Noise Canceling").performScrollTo().performClick()
        waitForSelected("Noise Canceling")

        val label = translateSettingId("windNoiseSuppression")
        val matcher = hasText(label) and isToggleable()
        waitForNode(matcher)
        val toggle = composeRule.onNode(matcher).performScrollTo()
        val wasOn = toggle.fetchSemanticsNode().config[SemanticsProperties.ToggleableState] == ToggleableState.On
        toggle.performClick()
        waitForToggle(label, !wasOn)
    }

    @Test
    fun testNoiseCancelingMode() {
        connectDemo()
        composeRule.onNodeWithText(getString(R.string.sound_overview_customize)).performScrollTo().performClick()
        composeRule.onNodeWithText("Noise Canceling").performClick()
        waitForSelected("Noise Canceling")
        composeRule.onNodeWithText("Noise Canceling").assertIsSelected()
        composeRule.onNodeWithText("Normal").performClick()
        waitForSelected("Normal")
        composeRule.onNodeWithText("Normal").assertIsSelected()
        composeRule.onNodeWithText("Noise Canceling").assertIsNotSelected()
        // The selection comes back from the device and survives leaving the page.
        composeRule.onNodeWithContentDescription(getString(R.string.back)).performClick()
        composeRule.onNodeWithText("Normal").assertIsSelected()
    }

    @Test
    fun testPresetEqualizerProfile() {
        connectDemo()
        openAllSettingsGroup(getString(R.string.equalizer))
        composeRule.onNodeWithText("Acoustic").performScrollTo().performClick()
        waitForSelected("Acoustic")
        composeRule.onNodeWithText("Acoustic").assertIsSelected()
        composeRule.onNodeWithContentDescription(getString(R.string.back)).performClick()
        composeRule.onNodeWithContentDescription(getString(R.string.back)).performClick()
        openAllSettingsGroup(getString(R.string.equalizer))
        composeRule.onNodeWithText("Acoustic").performScrollTo().assertIsSelected()
    }

    @Test
    fun testCustomEqualizerProfile() {
        connectDemo()
        openSavedProfiles()
        saveEqualizerProfile("Test Profile 2")
        composeRule.onNodeWithText("Test Profile 2").performClick()
        waitForNode(hasContentDescription(getString(R.string.in_effect)))
        composeRule.onNodeWithContentDescription(getString(R.string.in_effect)).assertExists()
        deleteEqualizerProfile("Test Profile 2")
    }

    @Test
    fun testExportEqualizerProfile() {
        connectDemo()
        openEqualizer()
        saveEqualizerProfile("Test Profile")
        openProfileTransfer()
        composeRule.onNode(hasText("Test Profile") and isToggleable()).performScrollTo().performClick()
        waitForToggle("Test Profile", true)
        composeRule.onNode(hasText("Test Profile") and isToggleable()).assertIsOn()
        composeRule.onNodeWithText(getString(R.string.sound_profile_copy)).performScrollTo().performClick()
        // read on the test thread: waitUntil checks its condition outside of the UI thread
        fun copied() =
            composeRule.activity.getSystemService<ClipboardManager>()?.primaryClip?.getItemAt(0)?.text?.toString()
                .orEmpty()
        composeRule.waitUntil(uiTimeoutMillis()) { copied().contains(""""name":"Test Profile"""") }
        assertTrue(copied(), copied().startsWith("[") && copied().endsWith("]"))
    }

    @Test
    fun testEqualizer() {
        connectDemo()
        openEqualizer()
        composeRule.onNodeWithText(getString(R.string.sound_profile_enter_values)).performScrollTo().performClick()
        val frequency = getString(R.string.hz, 100)
        composeRule.onNode(hasText(frequency) and hasSetTextAction()).performTextClearance()
        composeRule.onNode(hasText(frequency) and hasSetTextAction()).performTextInput("2")
        composeRule.onNodeWithText(getString(R.string.sound_profile_apply)).performScrollTo().performClick()
        val bandDescription = getString(R.string.sound_profile_band_accessibility, frequency, "2")
        waitForNode(hasContentDescription(bandDescription))
        composeRule.onNodeWithContentDescription(bandDescription).performScrollTo().assertExists()
        composeRule.onNodeWithContentDescription(bandDescription)
            .performSemanticsAction(SemanticsActions.SetProgress) { it(-60f) }
        waitForNode(hasContentDescription(getString(R.string.sound_profile_band_accessibility, frequency, "-6")))
        composeRule.onNodeWithContentDescription(
            getString(R.string.sound_profile_band_accessibility, frequency, "-6"),
        ).assertExists()
        // Reopening numeric entry proves that the backend received the slider value.
        composeRule.onNodeWithText(getString(R.string.sound_profile_enter_values)).performScrollTo().performClick()
        composeRule.onNode(hasText(frequency) and hasSetTextAction()).assertTextContains("-6")
        composeRule.onNode(hasText(frequency) and hasSetTextAction()).performTextClearance()
        composeRule.onNode(hasText(frequency) and hasSetTextAction()).performTextInput("1000")
        composeRule.onNodeWithText(getString(R.string.sound_profile_apply)).performScrollTo().assertIsNotEnabled()
    }

    @Test
    fun testImportString() {
        connectDemo()
        openSavedProfiles()
        openProfileTransfer()
        val json = """[{"name": "test profile", "volumeAdjustments": [0.0, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7]}]"""
        composeRule.runOnIdle {
            composeRule.activity.getSystemService<ClipboardManager>()
                ?.setPrimaryClip(ClipData.newPlainText("profiles", json))
        }
        composeRule.onNodeWithText(getString(R.string.sound_profile_paste)).performScrollTo().performClick()
        // a look at the file comes first, so nothing is imported or replaced by surprise
        waitForNode(hasText(getString(R.string.sound_profile_import_preview_title)))
        composeRule.onNodeWithText(getString(R.string.sound_profile_import_new)).assertExists()
        val importButton = composeRule.activity.resources.getQuantityString(R.plurals.sound_profile_import_button, 1, 1)
        composeRule.onNodeWithText(importButton).performClick()
        val imported = composeRule.activity.resources.getQuantityString(R.plurals.sound_profile_imported, 1, 1)
        waitForNode(hasText(imported))
        waitForNode(hasContentDescription(getString(R.string.sound_profile_more_named, "test profile")))
    }

    @Test
    fun testPastingSomethingElseExplainsWhatIsWrong() {
        connectDemo()
        openSavedProfiles()
        openProfileTransfer()
        composeRule.runOnIdle {
            composeRule.activity.getSystemService<ClipboardManager>()
                ?.setPrimaryClip(ClipData.newPlainText("text", "not profiles"))
        }
        composeRule.onNodeWithText(getString(R.string.sound_profile_paste)).performScrollTo().performClick()
        waitForNode(hasText(getString(R.string.sound_profile_not_profiles)))
    }
}
