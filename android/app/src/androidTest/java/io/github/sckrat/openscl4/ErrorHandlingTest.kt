package io.github.sckrat.openscl4

import android.content.Context
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import dagger.Module
import dagger.Provides
import dagger.hilt.InstallIn
import dagger.hilt.android.qualifiers.ApplicationContext
import dagger.hilt.android.testing.BindValue
import dagger.hilt.android.testing.HiltAndroidTest
import dagger.hilt.android.testing.UninstallModules
import dagger.hilt.components.SingletonComponent
import io.github.sckrat.openscl4.actions.addDemoDevice
import io.github.sckrat.openscl4.actions.awaitListItem
import io.github.sckrat.openscl4.features.modular.DeviceSelectionDiscovery
import io.github.sckrat.openscl4.features.modular.ModularCatalogModule
import io.github.sckrat.openscl4.features.modular.SavedDevicesCatalog
import io.github.sckrat.openscl4.features.modular.SavedDevicesCatalogException
import io.github.sckrat.openscl4.features.modular.SavedDevicesFailure
import io.github.sckrat.openscl4.lib.bindings.ModularDiscovery
import io.github.sckrat.openscl4.lib.bindings.translateDeviceModel
import io.github.sckrat.openscl4.lib.wrapper.PairedDevice
import io.github.sckrat.openscl4.ui.deviceselection.splitBrand
import org.junit.Test

@UninstallModules(ModularCatalogModule::class)
@HiltAndroidTest
class ErrorHandlingTest : AppRootTestBase() {
    private val savedDemo = FailingSavedDevicesCatalog()
    private val modelName get() = translateDeviceModel("SoundcoreA3954")

    @BindValue
    val catalog: SavedDevicesCatalog = savedDemo

    @Test
    fun showsToastWhenErrorPairing() {
        savedDemo.refusePair = true

        addDemoDevice(composeRule, modelName)
        composeRule.waitUntil(uiTimeoutMillis()) {
            toasts.any { it == getString(R.string.error_pairing) }
        }
    }

    @Test
    fun showsFailureAndRetryWhenTheSavedDeviceCannotBeRead() {
        addDemoDevice(composeRule, modelName)
        val card = hasText(splitBrand(modelName).second) and hasClickAction()
        awaitListItem(composeRule, card)

        savedDemo.refuseRead = true
        composeRule.onNode(card).performClick()

        val failure = getString(R.string.session_failure_transport)
        composeRule.waitUntil(uiTimeoutMillis()) {
            composeRule.onAllNodes(hasText(failure)).fetchSemanticsNodes().isNotEmpty()
        }
        composeRule.onNodeWithText(getString(R.string.sound_overview_retry)).assertExists()
    }

    @Module
    @InstallIn(SingletonComponent::class)
    object DiscoveryModule {
        @Provides
        fun discovery(@ApplicationContext context: Context): ModularDiscovery =
            ModularCatalogModule.provideModularDiscovery(context)

        @Provides
        fun deviceSelection(
            @ApplicationContext context: Context,
            discovery: ModularDiscovery,
        ): DeviceSelectionDiscovery = ModularCatalogModule.provideDeviceSelectionDiscovery(context, discovery)
    }

    private class FailingSavedDevicesCatalog : SavedDevicesCatalog {
        @Volatile
        var refusePair = false

        @Volatile
        var refuseRead = false

        @Volatile
        private var saved: PairedDevice? = null

        override suspend fun list(): List<PairedDevice> {
            if (refuseRead) throw SavedDevicesCatalogException(SavedDevicesFailure.STORAGE)
            return listOfNotNull(saved)
        }

        override suspend fun pair(device: PairedDevice) {
            if (refusePair) throw SavedDevicesCatalogException(SavedDevicesFailure.STORAGE)
            saved = device
        }

        override suspend fun unpair(macAddress: String) {
            if (saved?.macAddress.equals(macAddress, ignoreCase = true)) saved = null
        }
    }
}
