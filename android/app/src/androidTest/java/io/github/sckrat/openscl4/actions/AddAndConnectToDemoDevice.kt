package io.github.sckrat.openscl4.actions

import android.content.Context
import androidx.activity.ComponentActivity
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasScrollAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.AndroidComposeTestRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToNode
import dagger.hilt.EntryPoint
import dagger.hilt.InstallIn
import dagger.hilt.android.EntryPointAccessors
import dagger.hilt.components.SingletonComponent
import io.github.sckrat.openscl4.R
import io.github.sckrat.openscl4.features.modular.SavedDevicesCatalog
import io.github.sckrat.openscl4.lib.bindings.translateDeviceModel
import io.github.sckrat.openscl4.ui.deviceselection.splitBrand
import io.github.sckrat.openscl4.uiTimeoutMillis
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertFalse
import org.junit.Assert.assertSame
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.rules.TestRule

fun <Rule : TestRule, A : ComponentActivity> addAndConnectToDemoDevice(
    composeRule: AndroidComposeTestRule<Rule, A>,
    modelName: String,
) {
    val catalog = savedDevicesCatalog(composeRule.activity)
    val savedDemo = runBlocking { catalog.list() }
        .firstOrNull { it.isDemo && translateDeviceModel(it.model) == modelName }
    if (savedDemo == null) {
        addDemoDevice(composeRule, modelName)
    }
    // My devices shows the name without the brand and marks demo devices ("Demo" on a row, "SOUNDCORE · DEMO" on the
    // featured card); both are tappable as a whole.
    val demoLabel = composeRule.activity.getString(R.string.demo)
    val deviceMatcher = hasClickAction() and hasText(splitBrand(modelName).second) and
        hasText(demoLabel, substring = true, ignoreCase = true)
    // Pairing returns to the list before the native paired-device refresh completes.
    awaitListItem(composeRule, deviceMatcher)
    composeRule.onNode(deviceMatcher).performClick()
}

fun <Rule : TestRule, A : ComponentActivity> addDemoDevice(
    composeRule: AndroidComposeTestRule<Rule, A>,
    modelName: String,
) {
    val addLabel = composeRule.activity.getString(R.string.sound_add_device)
    awaitListItem(composeRule, hasText(addLabel))
    composeRule.onNodeWithText(addLabel).performClick()
    // The model cards show the name without the brand.
    val cardName = splitBrand(modelName).second
    composeRule.onNodeWithTag("modelList").performScrollToNode(hasText(cardName))
    composeRule.onNodeWithText(cardName).performClick()
    composeRule.onNodeWithText(composeRule.activity.getString(R.string.demo_mode)).performClick()
    awaitListItem(composeRule, hasText(modelName))
    composeRule.onNodeWithText(modelName).performClick()
    // Keep this helper usable by pairing-error tests: successful pairing is awaited
    // only by addAndConnectToDemoDevice, never by the operation under test itself.
}

/** Wait for asynchronous discovery/list refresh, then reveal a lazily composed item. */
internal fun <Rule : TestRule, A : ComponentActivity> awaitListItem(
    composeRule: AndroidComposeTestRule<Rule, A>,
    matcher: SemanticsMatcher,
) {
    composeRule.waitUntil(uiTimeoutMillis()) {
        if (composeRule.onAllNodes(hasScrollAction()).fetchSemanticsNodes().size != 1) {
            false
        } else {
            tryScrollToListItem {
                composeRule.onNode(hasScrollAction()).performScrollToNode(matcher)
            }
        }
    }
}

private fun tryScrollToListItem(scroll: () -> Unit): Boolean = try {
    scroll()
    true
} catch (error: AssertionError) {
    // Compose can append a semantics tree. Only the missing-item diagnostic itself is transient.
    val diagnostic = error.message?.lineSequence()?.firstOrNull() ?: throw error
    if (!diagnostic.startsWith("No node found that matches ") ||
        !diagnostic.endsWith(" in scrollable container")
    ) {
        throw error
    }
    false
}

internal fun savedDevicesCatalog(context: Context): SavedDevicesCatalog = EntryPointAccessors.fromApplication(
    context,
    DemoDeviceCatalogEntryPoint::class.java,
).savedDevicesCatalog()

@EntryPoint
@InstallIn(SingletonComponent::class)
interface DemoDeviceCatalogEntryPoint {
    fun savedDevicesCatalog(): SavedDevicesCatalog
}

class ListItemScrollTest {
    private val missing = "No node found that matches Liberty 4 Pro in scrollable container"

    @Test
    fun missingItemCanBeRetriedWithOrWithoutASemanticsDump() {
        assertFalse(tryScrollToListItem { throw AssertionError(missing) })
        assertFalse(tryScrollToListItem { throw AssertionError("$missing\nSemantics of the node:\nNode #1") })
        assertTrue(tryScrollToListItem {})
    }

    @Test
    fun otherAssertionsPropagateEvenIfTheirDetailsMentionTheMissingItem() {
        val errors = listOf(
            AssertionError(),
            AssertionError("Failed to scroll\n$missing"),
            AssertionError("No node found that matches Liberty 4 Pro\nDetails in scrollable container"),
        )
        for (error in errors) {
            assertSame(error, assertThrows(AssertionError::class.java) { tryScrollToListItem { throw error } })
        }
    }
}
