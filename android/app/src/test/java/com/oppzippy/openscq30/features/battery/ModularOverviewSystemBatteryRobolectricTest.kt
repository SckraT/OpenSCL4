package com.oppzippy.openscq30.features.battery

import android.app.Application
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.test.core.app.ApplicationProvider
import com.oppzippy.openscq30.features.preferences.DeviceUiPreferencesViewModel
import com.oppzippy.openscq30.features.preferences.Preferences
import com.oppzippy.openscq30.lib.wrapper.Setting
import com.oppzippy.openscq30.ui.sound.SoundOverview
import com.oppzippy.openscq30.ui.theme.OpenSCQ30Theme
import io.mockk.every
import io.mockk.mockk
import io.mockk.verify
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/**
 * #511: the overview the modular screen composes reads Android's own percentage in the composition that shows it.
 *
 * The address comes from the screen state, and the provider stands in for the hidden Android API. Every mode
 * change happens inside the one composition: nothing here reconnects, recreates the screen or waits a minute.
 *
 * A battery tile keeps its reading in one content description and clears the text below it, so the checks read
 * that description. The development model has no illustration, which keeps the hero card off the Hilt-injected
 * earbuds color: this composition needs neither a Hilt component nor a Hilt activity.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [33], application = Application::class)
class ModularOverviewSystemBatteryRobolectricTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val provider: SystemBatteryProvider = mockk()

    private lateinit var preferences: Preferences
    private lateinit var preferencesViewModel: DeviceUiPreferencesViewModel

    @Before
    fun resetPreferences() {
        preferences = Preferences(ApplicationProvider.getApplicationContext())
        preferences.systemBatteryMode = SystemBatteryMode.Off
        preferencesViewModel = DeviceUiPreferencesViewModel(preferences)
    }

    @Test
    fun aSingleBatteryDeviceShowsTheSystemPercentageAsSoonAsTheModeIsOn() {
        every { provider.percent(ADDRESS) } returns 55
        preferences.systemBatteryMode = SystemBatteryMode.SingleBatteryOnly
        showOverview(singleBatterySettings())

        assertShows("55%")
        assertHides("80%")
    }

    @Test
    fun aPairSwitchesToTheSystemPercentageInTheSameComposition() {
        every { provider.percent(ADDRESS) } returns 55
        preferences.systemBatteryMode = SystemBatteryMode.SingleBatteryOnly
        showOverview(pairSettings())
        assertShows("80%")
        assertShows("60%")
        assertHides("55%")

        preferences.systemBatteryMode = SystemBatteryMode.Always
        composeRule.waitForIdle()

        assertShows("55%")
        assertHides("80%")
        // the mode is part of the read key, so the same composition reads the percentage again
        verify(atLeast = 2) { provider.percent(ADDRESS) }
    }

    @Test
    fun aMissingSystemReadingFallsBackToTheDeviceLevels() {
        every { provider.percent(ADDRESS) } returns null
        preferences.systemBatteryMode = SystemBatteryMode.Always
        showOverview(pairSettings())

        assertShows("80%")
        assertShows("60%")
    }

    @Test
    fun turningTheModeOffReturnsTheDeviceLevelsAtOnce() {
        every { provider.percent(ADDRESS) } returns 55
        preferences.systemBatteryMode = SystemBatteryMode.Always
        showOverview(pairSettings())
        assertShows("55%")

        preferences.systemBatteryMode = SystemBatteryMode.Off
        composeRule.waitForIdle()

        assertShows("80%")
        assertHides("55%")
    }

    private fun assertShows(reading: String) {
        composeRule.onNodeWithContentDescription(reading, substring = true).assertExists()
    }

    private fun assertHides(reading: String) {
        composeRule.onNodeWithContentDescription(reading, substring = true).assertDoesNotExist()
    }

    private fun showOverview(settings: List<Pair<String, Setting>>) {
        composeRule.setContent {
            OpenSCQ30Theme(dynamicColor = false) {
                SoundOverview(
                    deviceModel = MODEL_WITHOUT_ILLUSTRATION,
                    settings = settings,
                    hasSound = false,
                    hasControls = false,
                    hasComfort = false,
                    hasConnections = false,
                    hasCase = false,
                    hasEffects = false,
                    hasPower = false,
                    macAddress = ADDRESS,
                    onSound = {},
                    onEqualizer = {},
                    onControls = {},
                    onComfort = {},
                    onConnections = {},
                    onSpatial = {},
                    onPower = {},
                    onCase = {},
                    onAllSettings = {},
                    setSettings = {},
                    preferences = preferencesViewModel,
                    systemBattery = SystemBatteryViewModel(provider),
                )
            }
        }
        composeRule.waitForIdle()
    }

    private fun pairSettings(): List<Pair<String, Setting>> = listOf(
        "twsStatus" to Setting.InformationSetting("Connected", "Connected"),
        "batteryLevelLeft" to Setting.InformationSetting("4/5", "80%"),
        "batteryLevelRight" to Setting.InformationSetting("3/5", "60%"),
    )

    private fun singleBatterySettings(): List<Pair<String, Setting>> = listOf(
        "batteryLevel" to Setting.InformationSetting("4/5", "80%"),
    )

    private companion object {
        const val ADDRESS = "AA:BB:CC:DD:EE:47"

        /** The library model without an illustration, so the card composes no Hilt-injected earbuds color. */
        const val MODEL_WITHOUT_ILLUSTRATION = "SoundcoreDevelopment"
    }
}
