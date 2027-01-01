package io.github.sckrat.openscl4.features.battery

import android.app.Application
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.test.core.app.ApplicationProvider
import io.github.sckrat.openscl4.features.equalizer.storage.LegacyEqualizerProfile
import io.github.sckrat.openscl4.features.modular.DeviceSessionState
import io.github.sckrat.openscl4.features.modular.ModularSessionToken
import io.github.sckrat.openscl4.features.modular.ModularSettingWriteFeedback
import io.github.sckrat.openscl4.features.modular.SessionAvailability
import io.github.sckrat.openscl4.features.modular.SessionBattery
import io.github.sckrat.openscl4.features.modular.SessionCatalogEntry
import io.github.sckrat.openscl4.features.modular.SessionConnection
import io.github.sckrat.openscl4.features.modular.SessionSettingKind
import io.github.sckrat.openscl4.features.modular.SessionSnapshot
import io.github.sckrat.openscl4.features.modular.SessionView
import io.github.sckrat.openscl4.features.preferences.DeviceUiPreferencesViewModel
import io.github.sckrat.openscl4.features.preferences.Preferences
import io.github.sckrat.openscl4.lib.wrapper.Setting
import io.github.sckrat.openscl4.ui.AppRootViewModel
import io.github.sckrat.openscl4.ui.DeviceScreen
import io.github.sckrat.openscl4.ui.ModularDeviceScreenState
import io.github.sckrat.openscl4.ui.ModularStoredPresetsUiState
import io.github.sckrat.openscl4.ui.PendingSettingWrite
import io.github.sckrat.openscl4.ui.devicesettings.ModularDeviceSettingsScreen
import io.github.sckrat.openscl4.ui.sound.SoundOverview
import io.github.sckrat.openscl4.ui.theme.OpenSCL4Theme
import io.mockk.every
import io.mockk.mockk
import io.mockk.verify
import kotlinx.coroutines.flow.MutableStateFlow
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
 * Besides the overview itself, the modular device screen and the root's device screen must pass their address
 * down to it: those checks render the production screen and the root's device screen rather than calling
 * [SoundOverview] with the address directly.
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
            OpenSCL4Theme(dynamicColor = false) {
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

    @Test
    fun theModularDeviceScreenPassesItsAddressToTheOverview() {
        every { provider.percent(ADDRESS) } returns 55
        preferences.systemBatteryMode = SystemBatteryMode.Always
        composeRule.setContent {
            OpenSCL4Theme(dynamicColor = false) {
                ModularDeviceSettingsScreen(
                    sessionState = readySessionState(),
                    pendingWrites = emptyMap(),
                    writeFeedback = null,
                    onBack = {},
                    onRetry = {},
                    onDisconnect = {},
                    setSettingValues = {},
                    macAddress = ADDRESS,
                    preferences = preferencesViewModel,
                    systemBattery = SystemBatteryViewModel(provider),
                )
            }
        }
        composeRule.waitForIdle()

        assertShows("55%")
        assertHides("80%")
        verify { provider.percent(ADDRESS) }
    }

    @Test
    fun theDeviceScreenPassesTheSavedTargetAddressToTheOverview() {
        every { provider.percent(ADDRESS) } returns 55
        preferences.systemBatteryMode = SystemBatteryMode.Always
        showDeviceScreen(
            modularScreen = ModularDeviceScreenState(ADDRESS, readySessionState()),
            requestedMacAddress = null,
        )

        assertShows("55%")
        assertHides("80%")
        verify { provider.percent(ADDRESS) }
    }

    @Test
    fun theDeviceScreenFallbackAddressReachesTheOverviewWhenTheSessionHasNoSavedTarget() {
        every { provider.percent(ADDRESS) } returns 55
        preferences.systemBatteryMode = SystemBatteryMode.Always
        showDeviceScreen(
            modularScreen = ModularDeviceScreenState(null, readySessionState()),
            requestedMacAddress = ADDRESS,
        )

        assertShows("55%")
        assertHides("80%")
        verify { provider.percent(ADDRESS) }
    }

    private fun showDeviceScreen(modularScreen: ModularDeviceScreenState, requestedMacAddress: String?) {
        composeRule.setContent {
            OpenSCL4Theme(dynamicColor = false) {
                DeviceScreen(
                    viewModel = deviceScreenViewModel(),
                    modularScreen = modularScreen,
                    requestedMacAddress = requestedMacAddress,
                    preferences = preferencesViewModel,
                    systemBattery = SystemBatteryViewModel(provider),
                    onShowDeviceList = {},
                    onDisconnected = {},
                )
            }
        }
        composeRule.waitForIdle()
    }

    private fun deviceScreenViewModel(): AppRootViewModel {
        val viewModel = mockk<AppRootViewModel>(relaxed = true)
        every { viewModel.modularPendingWrites } returns MutableStateFlow<Map<String, PendingSettingWrite>>(emptyMap())
        every { viewModel.modularWriteFeedback } returns MutableStateFlow<ModularSettingWriteFeedback?>(null)
        every { viewModel.modularStoredPresets } returns MutableStateFlow(ModularStoredPresetsUiState())
        every { viewModel.modularLegacyEqualizerProfiles } returns
            MutableStateFlow<List<LegacyEqualizerProfile>>(emptyList())
        every { viewModel.modularFeaturedSettingSlots } returns MutableStateFlow<List<String?>>(listOf(null, null))
        every { viewModel.modularQuickPresetSlots } returns MutableStateFlow<List<String?>>(listOf(null, null))
        return viewModel
    }

    private fun readySessionState(): DeviceSessionState = DeviceSessionState(
        sequence = 10,
        view = SessionView(
            revision = 3,
            generation = 1,
            connection = SessionConnection.Ready(modularSnapshot()),
        ),
        sessionToken = ModularSessionToken(3),
    )

    private fun modularSnapshot(): SessionSnapshot = SessionSnapshot(
        model = MODEL_WITHOUT_ILLUSTRATION,
        firmware = null,
        battery = SessionBattery(device = null, left = 80, right = 60, case = null),
        charging = null,
        mode = null,
        modePosition = null,
        catalog = listOf(
            SessionCatalogEntry(
                settingId = "twsStatus",
                category = "deviceInformation",
                kind = SessionSettingKind.INFORMATION,
                setting = Setting.InformationSetting("Connected", "Connected"),
                availability = SessionAvailability.Available,
            ),
            SessionCatalogEntry(
                settingId = "batteryLevelLeft",
                category = "deviceInformation",
                kind = SessionSettingKind.INFORMATION,
                setting = Setting.InformationSetting("4/5", "80%"),
                availability = SessionAvailability.Available,
            ),
            SessionCatalogEntry(
                settingId = "batteryLevelRight",
                category = "deviceInformation",
                kind = SessionSettingKind.INFORMATION,
                setting = Setting.InformationSetting("3/5", "60%"),
                availability = SessionAvailability.Available,
            ),
        ),
    )

    private companion object {
        const val ADDRESS = "AA:BB:CC:DD:EE:47"

        /** The library model without an illustration, so the card composes no Hilt-injected earbuds color. */
        const val MODEL_WITHOUT_ILLUSTRATION = "SoundcoreDevelopment"
    }
}
