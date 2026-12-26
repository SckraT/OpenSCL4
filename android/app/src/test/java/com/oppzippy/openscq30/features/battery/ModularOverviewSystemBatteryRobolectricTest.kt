package com.oppzippy.openscq30.features.battery

import android.app.Application
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.test.core.app.ApplicationProvider
import com.oppzippy.openscq30.features.equalizer.storage.LegacyEqualizerProfile
import com.oppzippy.openscq30.features.modular.ModularPilotAvailability
import com.oppzippy.openscq30.features.modular.ModularPilotBattery
import com.oppzippy.openscq30.features.modular.ModularPilotCatalogEntry
import com.oppzippy.openscq30.features.modular.ModularPilotConnection
import com.oppzippy.openscq30.features.modular.ModularPilotSettingKind
import com.oppzippy.openscq30.features.modular.ModularPilotSnapshot
import com.oppzippy.openscq30.features.modular.ModularPilotState
import com.oppzippy.openscq30.features.modular.ModularPilotView
import com.oppzippy.openscq30.features.modular.ModularSessionToken
import com.oppzippy.openscq30.features.modular.ModularSettingWriteFeedback
import com.oppzippy.openscq30.features.preferences.DeviceUiPreferencesViewModel
import com.oppzippy.openscq30.features.preferences.Preferences
import com.oppzippy.openscq30.features.soundcoredevice.service.ConnectionStatus
import com.oppzippy.openscq30.lib.wrapper.Setting
import com.oppzippy.openscq30.ui.DeviceScreen
import com.oppzippy.openscq30.ui.DeviceSettingsManager
import com.oppzippy.openscq30.ui.ModularDeviceScreenState
import com.oppzippy.openscq30.ui.ModularStoredPresetsUiState
import com.oppzippy.openscq30.ui.OpenSCQ30RootViewModel
import com.oppzippy.openscq30.ui.PendingSettingWrite
import com.oppzippy.openscq30.ui.devicesettings.ModularDeviceSettingsScreen
import com.oppzippy.openscq30.ui.sound.SoundOverview
import com.oppzippy.openscq30.ui.theme.OpenSCQ30Theme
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

    @Test
    fun theModularDeviceScreenPassesItsAddressToTheOverview() {
        every { provider.percent(ADDRESS) } returns 55
        preferences.systemBatteryMode = SystemBatteryMode.Always
        composeRule.setContent {
            OpenSCQ30Theme(dynamicColor = false) {
                ModularDeviceSettingsScreen(
                    pilotState = readyPilotState(),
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
            modularScreen = ModularDeviceScreenState(ADDRESS, readyPilotState()),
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
            modularScreen = ModularDeviceScreenState(null, readyPilotState()),
            requestedMacAddress = ADDRESS,
        )

        assertShows("55%")
        assertHides("80%")
        verify { provider.percent(ADDRESS) }
    }

    private fun showDeviceScreen(
        modularScreen: ModularDeviceScreenState,
        requestedMacAddress: String?,
    ) {
        composeRule.setContent {
            OpenSCQ30Theme(dynamicColor = false) {
                DeviceScreen(
                    viewModel = deviceScreenViewModel(),
                    status = ConnectionStatus.Disconnected,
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

    private fun deviceScreenViewModel(): OpenSCQ30RootViewModel {
        val viewModel = mockk<OpenSCQ30RootViewModel>(relaxed = true)
        every { viewModel.deviceSettingsManager } returns MutableStateFlow<DeviceSettingsManager?>(null)
        every { viewModel.modularPendingWrites } returns MutableStateFlow<Map<String, PendingSettingWrite>>(emptyMap())
        every { viewModel.modularWriteFeedback } returns MutableStateFlow<ModularSettingWriteFeedback?>(null)
        every { viewModel.modularStoredPresets } returns MutableStateFlow(ModularStoredPresetsUiState())
        every { viewModel.modularLegacyEqualizerProfiles } returns
            MutableStateFlow<List<LegacyEqualizerProfile>>(emptyList())
        every { viewModel.modularFeaturedSettingSlots } returns MutableStateFlow<List<String?>>(listOf(null, null))
        every { viewModel.modularQuickPresetSlots } returns MutableStateFlow<List<String?>>(listOf(null, null))
        return viewModel
    }

    private fun readyPilotState(): ModularPilotState = ModularPilotState(
        sequence = 10,
        view = ModularPilotView(
            revision = 3,
            generation = 1,
            connection = ModularPilotConnection.Ready(modularSnapshot()),
        ),
        sessionToken = ModularSessionToken(3),
    )

    private fun modularSnapshot(): ModularPilotSnapshot = ModularPilotSnapshot(
        model = MODEL_WITHOUT_ILLUSTRATION,
        firmware = null,
        battery = ModularPilotBattery(device = null, left = 80, right = 60, case = null),
        charging = null,
        mode = null,
        modePosition = null,
        catalog = listOf(
            ModularPilotCatalogEntry(
                settingId = "twsStatus",
                category = "deviceInformation",
                kind = ModularPilotSettingKind.INFORMATION,
                setting = Setting.InformationSetting("Connected", "Connected"),
                availability = ModularPilotAvailability.Available,
            ),
            ModularPilotCatalogEntry(
                settingId = "batteryLevelLeft",
                category = "deviceInformation",
                kind = ModularPilotSettingKind.INFORMATION,
                setting = Setting.InformationSetting("4/5", "80%"),
                availability = ModularPilotAvailability.Available,
            ),
            ModularPilotCatalogEntry(
                settingId = "batteryLevelRight",
                category = "deviceInformation",
                kind = ModularPilotSettingKind.INFORMATION,
                setting = Setting.InformationSetting("3/5", "60%"),
                availability = ModularPilotAvailability.Available,
            ),
        ),
    )

    private companion object {
        const val ADDRESS = "AA:BB:CC:DD:EE:47"

        /** The library model without an illustration, so the card composes no Hilt-injected earbuds color. */
        const val MODEL_WITHOUT_ILLUSTRATION = "SoundcoreDevelopment"
    }
}
