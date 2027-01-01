package io.github.sckrat.openscl4

import androidx.compose.material3.MaterialTheme
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import dagger.hilt.android.testing.HiltAndroidTest
import io.github.sckrat.openscl4.lib.bindings.AndroidDatabaseRecoveryCandidate
import io.github.sckrat.openscl4.ui.deviceselection.SavedDatabaseRecoveryDialog
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

@HiltAndroidTest
class SavedDatabaseRecoveryUiTest : EmptyActivityTestBase() {
    @Test
    fun userMustSelectAndConfirmAnExactCandidate() {
        val first = AndroidDatabaseRecoveryCandidate(true, "source.sqlite", 2uL, 3uL, 4uL, 11uL)
        val second = AndroidDatabaseRecoveryCandidate(false, "openscl4.sqlite", 1uL, 0uL, 0uL, 12uL)
        var recovered: AndroidDatabaseRecoveryCandidate? = null
        composeRule.setContent {
            MaterialTheme {
                SavedDatabaseRecoveryDialog(
                    message = "Ambiguous databases",
                    candidates = listOf(first, second),
                    busy = false,
                    onRecover = { recovered = it },
                    onRetry = {},
                )
            }
        }
        val use = composeRule.onNodeWithText(getString(R.string.saved_database_recovery_use))
        use.assertIsNotEnabled()
        composeRule.onNodeWithText(first.name).assertDoesNotExist()
        composeRule.onNodeWithText(second.name).assertExists()
        composeRule.onNodeWithText(getString(R.string.saved_database_recovery_legacy)).performClick()
        composeRule.runOnIdle { assertNull(recovered) }
        use.performClick()
        composeRule.runOnIdle { assertEquals(first, recovered) }
    }
}
