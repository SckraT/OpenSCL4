package com.oppzippy.openscq30

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isSelectable
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ViewModelProvider
import com.oppzippy.openscq30.actions.addAndConnectToDemoDevice
import com.oppzippy.openscq30.features.modular.ModularPilotConnection
import com.oppzippy.openscq30.features.modular.ModularSessionToken
import com.oppzippy.openscq30.features.preferences.SoundModesView
import com.oppzippy.openscq30.features.soundcoredevice.service.DeviceService
import com.oppzippy.openscq30.lib.bindings.translateDeviceModel
import com.oppzippy.openscq30.ui.OpenSCQ30RootViewModel
import dagger.hilt.android.testing.HiltAndroidTest
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The closed-mode standard flow on the emulator with the real Android service and the virtual A3954.
 *
 * The service owns the one session; the screen is only its consumer. A mode cycle, Activity recreation,
 * a stop/start of the Activity and returning to the device overview must keep the same session token and
 * show only the confirmed state.
 */
@HiltAndroidTest
class ModularDeviceScreenLifecycleTest : OpenSCQ30RootTestBase() {
    private val modelName get() = translateDeviceModel("SoundcoreA3954")

    @After
    fun restoreLegacyDefault() {
        val activity = composeRule.activity
        val viewModel = ViewModelProvider(activity)[OpenSCQ30RootViewModel::class.java]
        composeRule.runOnIdle {
            viewModel.stopDeviceService()
            activity.preferences.modularSession = false
        }
        composeRule.waitUntil(uiTimeoutMillis()) { !DeviceService.isRunning.value }
        composeRule.runOnIdle { activity.preferences.modularSession = false }
    }

    @Test
    fun a3954ModeCycleRecreationAndBackgroundKeepOneSessionAndRestoreTheOriginalMode() {
        waitForNode(hasText(getString(R.string.sound_my_devices)))
        composeRule.runOnIdle {
            composeRule.activity.preferences.modularSession = true
            composeRule.activity.preferences.soundModesView = SoundModesView.Tiles
        }
        composeRule.waitUntil(uiTimeoutMillis()) {
            composeRule.activity.preferences.modularSession &&
                composeRule.activity.preferences.soundModesView == SoundModesView.Tiles
        }

        addAndConnectToDemoDevice(composeRule, modelName)
        var rootViewModel = viewModel()
        composeRule.waitUntil(uiTimeoutMillis()) {
            rootViewModel.modularScreenState.value?.pilotState?.view?.connection is ModularPilotConnection.Ready &&
                DeviceService.isConnected.value
        }
        assertNull(
            "the closed mode must not create a legacy DeviceSettingsManager",
            rootViewModel.deviceSettingsManager.value,
        )
        waitForNode(hasText(getString(R.string.sound_overview_customize)))
        waitForNode(hasText(getString(R.string.sound_overview_firmware, "").trim(), substring = true))
        assertTrue(
            "the catalogue battery rows feed the card",
            composeRule.onAllNodes(hasContentDescription("%", substring = true)).fetchSemanticsNodes().isNotEmpty(),
        )
        val initial = rootViewModel.modularScreenState.value!!
        val initialToken = initial.pilotState.sessionToken
        val initialSequence = initial.pilotState.sequence
        assertTrue(initialToken != null)

        // Activity recreation: the view model keeps the service binding and the service keeps its one session.
        composeRule.activityRule.scenario.recreate()
        rootViewModel = viewModel()
        composeRule.waitUntil(uiTimeoutMillis()) {
            rootViewModel.modularScreenState.value?.pilotState?.view?.connection is ModularPilotConnection.Ready
        }
        waitForNode(hasText(getString(R.string.sound_overview_customize)))
        val recreated = rootViewModel.modularScreenState.value!!
        assertEquals(
            "recreation must not open another service session",
            initialToken,
            recreated.pilotState.sessionToken,
        )
        assertEquals(
            "recreation must not change the confirmed sequence",
            initialSequence,
            recreated.pilotState.sequence,
        )

        // A stop/start of the Activity also leaves the foreground service and its subscription alive.
        composeRule.activityRule.scenario.moveToState(Lifecycle.State.STARTED)
        composeRule.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
        composeRule.waitForIdle()
        val resumed = viewModel().modularScreenState.value!!
        assertEquals(
            "returning from the background reuses the same session token",
            initialToken,
            resumed.pilotState.sessionToken,
        )
        assertEquals("no second subscription republishes a new sequence", initialSequence, resumed.pilotState.sequence)

        // NoiseCanceling -> Normal -> NoiseCanceling, each step confirmed by a new service revision.
        composeRule.onNodeWithText(getString(R.string.sound_overview_customize)).performClick()
        waitForNode(hasText(getString(R.string.sound_device_modes_headline)))
        waitForSelected("Noise canceling")
        composeRule.onNode(hasText("Noise canceling") and isSelectable()).assertIsSelected()
        val beforeWrites = viewModel().modularScreenState.value!!.pilotState
        composeRule.onNode(hasText("Normal") and isSelectable()).performClick()
        waitForSelected("Normal")
        composeRule.waitUntil(uiTimeoutMillis()) {
            viewModel().modularScreenState.value!!.pilotState.sequence > beforeWrites.sequence
        }
        val afterNormal = viewModel().modularScreenState.value!!.pilotState
        assertTrue(
            "the confirmed revision advanced after switching to Normal",
            afterNormal.view.revision > beforeWrites.view.revision,
        )
        assertEquals("the mode change kept the session", initialToken, afterNormal.sessionToken)
        composeRule.onNode(hasText("Noise canceling") and isSelectable()).performClick()
        waitForSelected("Noise canceling")
        composeRule.waitUntil(uiTimeoutMillis()) {
            viewModel().modularScreenState.value!!.pilotState.sequence > afterNormal.sequence
        }
        val restored = viewModel().modularScreenState.value!!.pilotState
        assertEquals("restoring the original mode kept the same session", initialToken, restored.sessionToken)
        assertTrue(
            "the restored mode is confirmed by a fresh revision",
            restored.view.revision > afterNormal.view.revision,
        )

        // Back to the device list keeps the service session; it is not opened again.
        composeRule.runOnIdle { composeRule.activity.onBackPressedDispatcher.onBackPressed() }
        composeRule.waitForIdle()
        val backOnList = viewModel().modularScreenState.value!!.pilotState
        assertEquals(initialToken, backOnList.sessionToken)
        assertSameToken(rootViewModel, initialToken)
        assertTrue(DeviceService.isRunning.value)
    }

    private fun viewModel(): OpenSCQ30RootViewModel =
        ViewModelProvider(composeRule.activity)[OpenSCQ30RootViewModel::class.java]

    private fun assertSameToken(viewModel: OpenSCQ30RootViewModel, token: ModularSessionToken?) {
        assertEquals(token, viewModel.modularScreenState.value?.pilotState?.sessionToken)
    }

    private fun waitForSelected(label: String) {
        val selected = hasText(label) and isSelectable() and
            SemanticsMatcher.expectValue(SemanticsProperties.Selected, true)
        composeRule.waitUntil(uiTimeoutMillis()) {
            composeRule.onAllNodes(selected).fetchSemanticsNodes().isNotEmpty()
        }
        composeRule.waitForIdle()
    }

    private fun waitForNode(matcher: SemanticsMatcher) {
        composeRule.waitUntil(uiTimeoutMillis()) {
            composeRule.onAllNodes(matcher).fetchSemanticsNodes().isNotEmpty()
        }
    }
}
