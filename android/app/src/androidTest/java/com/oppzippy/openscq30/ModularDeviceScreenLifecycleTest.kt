package com.oppzippy.openscq30

import android.content.pm.ActivityInfo
import android.content.res.Configuration
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsNotSelected
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isSelectable
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ViewModelProvider
import androidx.test.platform.app.InstrumentationRegistry
import com.oppzippy.openscq30.actions.addAndConnectToDemoDevice
import com.oppzippy.openscq30.features.modular.ModularDeviceService
import com.oppzippy.openscq30.features.modular.ModularPilotConnection
import com.oppzippy.openscq30.features.modular.ModularPilotMode
import com.oppzippy.openscq30.features.modular.ModularPilotState
import com.oppzippy.openscq30.features.modular.ModularSessionToken
import com.oppzippy.openscq30.features.modular.snapshot
import com.oppzippy.openscq30.features.preferences.SoundModesView
import com.oppzippy.openscq30.features.soundcoredevice.service.DeviceService
import com.oppzippy.openscq30.lib.bindings.translateDeviceModel
import com.oppzippy.openscq30.lib.wrapper.Value
import com.oppzippy.openscq30.ui.OpenSCQ30RootViewModel
import dagger.hilt.EntryPoint
import dagger.hilt.InstallIn
import dagger.hilt.android.EntryPointAccessors
import dagger.hilt.android.testing.HiltAndroidTest
import dagger.hilt.components.SingletonComponent
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The closed-mode standard flow on the emulator with the real Android service and the virtual A3954.
 *
 * The service owns the one session; the screen is only its consumer. A mode cycle, Activity recreation,
 * a configuration rotation, a stop/start of the Activity, a confirmed update published while stopped and
 * returning to the device overview must keep the same session token and one service listener registration,
 * and show only the confirmed state.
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
        composeRule.waitUntil(uiTimeoutMillis()) { !DeviceService.isRunning.value && !modularService().isOpen }
        composeRule.runOnIdle { activity.preferences.modularSession = false }
    }

    @Test
    fun a3954ModeCycleRotationRecreationAndBackgroundKeepOneSessionAndRestoreTheOriginalMode() {
        enableClosedMode()
        val service = modularService()
        val subscriptionsBefore = service.subscriptionCount
        addAndConnectToDemoDevice(composeRule, modelName)
        var rootViewModel = viewModel()
        awaitReady(rootViewModel)
        assertEquals(
            "one connection opens one listener registration",
            subscriptionsBefore + 1,
            service.subscriptionCount,
        )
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

        // A real configuration rotation recreates the Activity without touching the service session.
        rotateTo(ActivityInfo.SCREEN_ORIENTATION_LANDSCAPE, Configuration.ORIENTATION_LANDSCAPE)
        rootViewModel = viewModel()
        awaitReady(rootViewModel)
        val rotated = requireReadyState(rootViewModel)
        assertEquals(
            "a landscape rotation must not open another service session",
            initialToken,
            rotated.sessionToken,
        )
        assertEquals(
            "a landscape rotation must not duplicate the subscription",
            initialSequence,
            rotated.sequence,
        )
        assertEquals(subscriptionsBefore + 1, service.subscriptionCount)

        rotateTo(ActivityInfo.SCREEN_ORIENTATION_PORTRAIT, Configuration.ORIENTATION_PORTRAIT)
        rootViewModel = viewModel()
        awaitReady(rootViewModel)
        val rotatedBack = requireReadyState(rootViewModel)
        assertEquals(initialToken, rotatedBack.sessionToken)
        assertEquals(initialSequence, rotatedBack.sequence)
        assertEquals(subscriptionsBefore + 1, service.subscriptionCount)

        // Activity recreation: the view model keeps the service binding and the service keeps its one session.
        composeRule.activityRule.scenario.recreate()
        rootViewModel = viewModel()
        awaitReady(rootViewModel)
        val recreated = requireReadyState(rootViewModel)
        assertEquals(
            "recreation must not open another service session",
            initialToken,
            recreated.sessionToken,
        )
        assertEquals(
            "recreation must not change the confirmed sequence",
            initialSequence,
            recreated.sequence,
        )
        assertEquals(subscriptionsBefore + 1, service.subscriptionCount)

        // A stop/start of the Activity also leaves the foreground service and its subscription alive.
        composeRule.activityRule.scenario.moveToState(Lifecycle.State.STARTED)
        composeRule.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
        composeRule.waitForIdle()
        val resumed = requireReadyState(viewModel())
        assertEquals(
            "returning from the background reuses the same session token",
            initialToken,
            resumed.sessionToken,
        )
        assertEquals("no second subscription republishes a new sequence", initialSequence, resumed.sequence)
        assertEquals(subscriptionsBefore + 1, service.subscriptionCount)

        // NoiseCanceling -> Normal -> NoiseCanceling, each step confirmed by a new service revision.
        composeRule.onNodeWithText(getString(R.string.sound_overview_customize)).performClick()
        waitForNode(hasText(getString(R.string.sound_device_modes_headline)))
        waitForSelected("Noise canceling")
        composeRule.onNode(hasText("Noise canceling") and isSelectable()).assertIsSelected()
        val beforeWrites = requireReadyState(viewModel())
        composeRule.onNode(hasText("Normal") and isSelectable()).performClick()
        waitForSelected("Normal")
        composeRule.waitUntil(uiTimeoutMillis()) {
            viewModel().modularScreenState.value!!.pilotState.sequence > beforeWrites.sequence
        }
        val afterNormal = requireReadyState(viewModel())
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
        val restored = requireReadyState(viewModel())
        assertEquals("restoring the original mode kept the same session", initialToken, restored.sessionToken)
        assertTrue(
            "the restored mode is confirmed by a fresh revision",
            restored.view.revision > afterNormal.view.revision,
        )

        // Back to the device list keeps the service session; it is not opened again.
        composeRule.runOnIdle { composeRule.activity.onBackPressedDispatcher.onBackPressed() }
        composeRule.waitForIdle()
        val backOnList = requireReadyState(viewModel())
        assertEquals(initialToken, backOnList.sessionToken)
        assertEquals(subscriptionsBefore + 1, service.subscriptionCount)
        assertTrue(DeviceService.isRunning.value)
    }

    @Test
    fun aConfirmedModeChangePublishedWhileStoppedAppearsOnResumeWithoutANewSubscription() {
        enableClosedMode()
        val service = modularService()
        val subscriptionsBefore = service.subscriptionCount
        addAndConnectToDemoDevice(composeRule, modelName)
        val rootViewModel = viewModel()
        awaitReady(rootViewModel)
        val initial = requireReadyState(rootViewModel)
        val initialToken = initial.sessionToken
        assertEquals(
            "one connection opens one listener registration",
            subscriptionsBefore + 1,
            service.subscriptionCount,
        )

        waitForNode(hasText(getString(R.string.sound_overview_customize)))
        composeRule.onNodeWithText(getString(R.string.sound_overview_customize)).performClick()
        waitForNode(hasText(getString(R.string.sound_device_modes_headline)))
        waitForSelected("Noise canceling")

        composeRule.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
        var published = initial
        try {
            InstrumentationRegistry.getInstrumentation().runOnMainSync {
                rootViewModel.setModularSettingValues(
                    listOf("ambientSoundMode" to Value.StringValue("Normal")),
                )
            }
            published = awaitRootState(rootViewModel) { state ->
                state.sequence > initial.sequence && state.snapshot()?.mode == ModularPilotMode.NORMAL
            }
            assertEquals("a background update keeps the same session", initialToken, published.sessionToken)
            assertTrue(
                "the background update is confirmed by a new revision",
                published.sequence > initial.sequence && published.view.revision > initial.view.revision,
            )
            assertEquals(
                "a confirmed update while stopped must not add a listener registration",
                subscriptionsBefore + 1,
                service.subscriptionCount,
            )
        } finally {
            composeRule.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
        }

        composeRule.waitForIdle()
        waitForSelected("Normal")
        composeRule.onNode(hasText("Noise canceling") and isSelectable()).assertIsNotSelected()
        val resumed = requireReadyState(viewModel())
        assertEquals("resuming keeps the confirmed background revision", published.sequence, resumed.sequence)
        assertEquals("resuming keeps the same session", initialToken, resumed.sessionToken)
        assertEquals(subscriptionsBefore + 1, service.subscriptionCount)
    }

    private fun enableClosedMode() {
        waitForNode(hasText(getString(R.string.sound_my_devices)))
        composeRule.runOnIdle {
            composeRule.activity.preferences.modularSession = true
            composeRule.activity.preferences.soundModesView = SoundModesView.Tiles
        }
        composeRule.waitUntil(uiTimeoutMillis()) {
            composeRule.activity.preferences.modularSession &&
                composeRule.activity.preferences.soundModesView == SoundModesView.Tiles
        }
    }

    private fun viewModel(): OpenSCQ30RootViewModel =
        ViewModelProvider(composeRule.activity)[OpenSCQ30RootViewModel::class.java]

    private fun modularService(): ModularDeviceService = EntryPointAccessors.fromApplication(
        composeRule.activity.applicationContext,
        ModularLifecycleEntryPoint::class.java,
    ).modularDeviceService()

    private fun awaitReady(viewModel: OpenSCQ30RootViewModel): ModularPilotState = awaitRootState(viewModel) { state ->
        state.view.connection is ModularPilotConnection.Ready
    }

    private fun requireReadyState(viewModel: OpenSCQ30RootViewModel): ModularPilotState =
        viewModel.modularScreenState.value?.pilotState
            ?.takeIf { it.view.connection is ModularPilotConnection.Ready }
            ?: error("the modular screen is not showing a confirmed state")

    private fun awaitRootState(
        viewModel: OpenSCQ30RootViewModel,
        timeoutMillis: Long = uiTimeoutMillis(),
        predicate: (ModularPilotState) -> Boolean,
    ): ModularPilotState {
        val deadline = System.nanoTime() + timeoutMillis * 1_000_000
        while (System.nanoTime() < deadline) {
            val state = viewModel.modularScreenState.value?.pilotState
            if (state != null && predicate(state)) return state
            Thread.sleep(20)
        }
        throw AssertionError(
            "the modular state did not reach the expected value: ${viewModel.modularScreenState.value}",
        )
    }

    private fun rotateTo(requestedOrientation: Int, configurationOrientation: Int) {
        composeRule.runOnIdle { composeRule.activity.requestedOrientation = requestedOrientation }
        composeRule.waitUntil(uiTimeoutMillis()) {
            composeRule.activity.resources.configuration.orientation == configurationOrientation &&
                viewModel().modularScreenState.value?.pilotState?.view?.connection is ModularPilotConnection.Ready
        }
        composeRule.waitForIdle()
        waitForNode(hasText(getString(R.string.sound_overview_customize)))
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

@EntryPoint
@InstallIn(SingletonComponent::class)
internal interface ModularLifecycleEntryPoint {
    fun modularDeviceService(): ModularDeviceService
}
