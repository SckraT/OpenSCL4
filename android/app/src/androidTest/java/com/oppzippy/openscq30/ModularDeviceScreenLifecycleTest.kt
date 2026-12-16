package com.oppzippy.openscq30

import android.content.pm.ActivityInfo
import android.content.res.Configuration
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsNotSelected
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isSelectable
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performSemanticsAction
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
import com.oppzippy.openscq30.lib.bindings.clientFormatEqualizerValue
import com.oppzippy.openscq30.lib.bindings.translateDeviceModel
import com.oppzippy.openscq30.lib.wrapper.Setting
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

    @Test
    fun a3954EqualizerPresetLiveBandAndModeChangeStayConfirmedOnOneSession() {
        enableClosedMode()
        val service = modularService()
        val subscriptionsBefore = service.subscriptionCount
        addAndConnectToDemoDevice(composeRule, modelName)
        val rootViewModel = viewModel()
        awaitReady(rootViewModel)
        val initial = requireReadyState(rootViewModel)
        val initialToken = initial.sessionToken
        val initialSequence = initial.sequence
        val confirmed = requireNotNull(initial.snapshot())
        val presetEntry = confirmed.catalog.single { it.settingId == "presetEqualizerProfile" }
            .setting as Setting.PresetEqualizerProfileSelect
        val curveEntry = confirmed.catalog.single { it.settingId == "volumeAdjustments" }
            .setting as Setting.EqualizerSetting
        assertEquals("the A3954 exposes its eight visible bands", 8, curveEntry.setting.bandHz.size)
        val firstPresetIndex = presetEntry.presets.indices.first {
            presetEntry.presets[it] != curveEntry.value
        }

        waitForNode(hasText(getString(R.string.sound_overview_customize)))
        composeRule.onNode(hasText(getString(R.string.equalizer)) and hasClickAction())
            .performScrollTo().performClick()
        waitForNode(hasTestTag("sound_setting_volumeAdjustments"))
        waitForNode(hasText(getString(R.string.sound_profile_band_count, 8)))

        // A factory profile is one typed catalog write, confirmed by fresh state and shown by the feedback.
        val firstName = presetEntry.select.options[firstPresetIndex]
        val firstCurve = presetEntry.presets[firstPresetIndex]
        composeRule.onNodeWithTag("modular_eq_preset_$firstName").performScrollTo().performClick()
        val afterPreset = awaitRootState(rootViewModel) { state ->
            state.sequence > initialSequence && state.confirmedCurve() == firstCurve
        }
        assertEquals("the preset write keeps the one service session", initialToken, afterPreset.sessionToken)
        waitForNode(hasText(getString(R.string.modular_write_applied_confirmed)))
        assertEquals(subscriptionsBefore + 1, service.subscriptionCount)

        // Moving a band publishes the live equalizer value and commits the same typed curve on release.
        val target = if (firstCurve[0] == 60.toShort()) 30.toShort() else 60.toShort()
        val bandDescription = getString(
            R.string.sound_profile_band_accessibility,
            getString(R.string.hz, curveEntry.setting.bandHz[0].toInt()),
            clientFormatEqualizerValue(firstCurve[0], curveEntry.setting.fractionDigits),
        )
        composeRule.onNodeWithContentDescription(bandDescription)
            .performSemanticsAction(SemanticsActions.SetProgress) { setProgress ->
                setProgress(target.toFloat())
            }
        val liveCurve = firstCurve.toMutableList().also { it[0] = target }
        val afterLive = awaitRootState(rootViewModel) { state ->
            state.sequence > afterPreset.sequence && state.confirmedCurve() == liveCurve
        }
        assertEquals("the live curve keeps the one service session", initialToken, afterLive.sessionToken)
        assertEquals(subscriptionsBefore + 1, service.subscriptionCount)

        // A factory preset submitted after the live curve applies last and is confirmed again.
        val secondPresetIndex = presetEntry.presets.indices.first {
            it != firstPresetIndex && presetEntry.presets[it] != liveCurve
        }
        val secondName = presetEntry.select.options[secondPresetIndex]
        val secondCurve = presetEntry.presets[secondPresetIndex]
        composeRule.onNodeWithTag("modular_eq_preset_$secondName").performScrollTo().performClick()
        val afterSecondPreset = awaitRootState(rootViewModel) { state ->
            state.sequence > afterLive.sequence && state.confirmedCurve() == secondCurve
        }
        assertEquals(initialToken, afterSecondPreset.sessionToken)
        assertEquals(subscriptionsBefore + 1, service.subscriptionCount)

        // Switching the sound mode after both writes keeps the confirmed curve and the one session.
        composeRule.onNodeWithContentDescription(getString(R.string.back)).performClick()
        waitForNode(hasText(getString(R.string.sound_overview_customize)))
        composeRule.onNodeWithText(getString(R.string.sound_overview_customize)).performClick()
        waitForNode(hasText(getString(R.string.sound_device_modes_headline)))
        composeRule.onNode(hasText("Normal") and isSelectable()).performClick()
        val afterMode = awaitRootState(rootViewModel) { state ->
            state.sequence > afterSecondPreset.sequence && state.snapshot()?.mode == ModularPilotMode.NORMAL
        }
        assertEquals("the mode change keeps the confirmed equalizer curve", secondCurve, afterMode.confirmedCurve())
        assertEquals(initialToken, afterMode.sessionToken)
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

    private fun ModularPilotState.confirmedCurve(): List<Short>? {
        val snapshot = snapshot() ?: return null
        val entry = snapshot.catalog.firstOrNull { it.settingId == "volumeAdjustments" } ?: return null
        return (entry.setting as? Setting.EqualizerSetting)?.value
    }
}

@EntryPoint
@InstallIn(SingletonComponent::class)
internal interface ModularLifecycleEntryPoint {
    fun modularDeviceService(): ModularDeviceService
}
