package com.oppzippy.openscq30

import android.Manifest
import android.content.res.Configuration
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsNotSelected
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasScrollAction
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isSelectable
import androidx.compose.ui.test.isSelected
import androidx.compose.ui.test.isToggleable
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.test.rule.GrantPermissionRule
import com.oppzippy.openscq30.features.modular.ModularPilotAvailability
import com.oppzippy.openscq30.features.modular.ModularPilotAvailabilityReason
import com.oppzippy.openscq30.features.modular.ModularPilotBattery
import com.oppzippy.openscq30.features.modular.ModularPilotCatalogEntry
import com.oppzippy.openscq30.features.modular.ModularPilotCommandFailure
import com.oppzippy.openscq30.features.modular.ModularPilotConnection
import com.oppzippy.openscq30.features.modular.ModularPilotFailure
import com.oppzippy.openscq30.features.modular.ModularPilotIoStage
import com.oppzippy.openscq30.features.modular.ModularPilotPeer
import com.oppzippy.openscq30.features.modular.ModularPilotPeerAction
import com.oppzippy.openscq30.features.modular.ModularPilotSettingKind
import com.oppzippy.openscq30.features.modular.ModularPilotSnapshot
import com.oppzippy.openscq30.features.modular.ModularPilotState
import com.oppzippy.openscq30.features.modular.ModularPilotTransportFailure
import com.oppzippy.openscq30.features.modular.ModularPilotView
import com.oppzippy.openscq30.features.modular.ModularPilotWriteOutcome
import com.oppzippy.openscq30.features.modular.ModularSessionToken
import com.oppzippy.openscq30.features.modular.ModularSettingWriteFeedback
import com.oppzippy.openscq30.lib.bindings.translateCategoryId
import com.oppzippy.openscq30.lib.bindings.translateDeviceModel
import com.oppzippy.openscq30.lib.bindings.translateSettingId
import com.oppzippy.openscq30.lib.wrapper.Equalizer
import com.oppzippy.openscq30.lib.wrapper.Range
import com.oppzippy.openscq30.lib.wrapper.Select
import com.oppzippy.openscq30.lib.wrapper.Setting
import com.oppzippy.openscq30.lib.wrapper.Value
import com.oppzippy.openscq30.ui.PendingSettingWrite
import com.oppzippy.openscq30.ui.deviceselection.splitBrand
import com.oppzippy.openscq30.ui.devicesettings.ModularDeviceSettingsScreen
import com.oppzippy.openscq30.ui.theme.OpenSCQ30Theme
import dagger.hilt.android.testing.HiltAndroidTest
import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/**
 * Compose tests of the existing map screen driven by the shared modular catalog.
 *
 * They render the same [ModularDeviceSettingsScreen] the closed-mode standard flow uses and vary only the
 * service snapshot it would publish. The A3062 and A3949 catalogs are hand-built snapshots shaped after
 * the ids, categories and mode options confirmed by the Rust `catalog_tests` on their virtual transports.
 * These tests cover UI behavior on that shape, not a live production open for those two models. Exhaustive
 * row, value and availability claims remain at the Rust `open_with` boundary: the exact A3949 row list and
 * the A3062 mode options, ranges and values are asserted there; a matching Compose fixture is not proof of
 * another entry or of a real-device offer.
 */
@HiltAndroidTest
class ModularDeviceSettingsScreenUiTest : EmptyActivityTestBase() {
    @get:Rule
    val notificationPermissionRule: GrantPermissionRule =
        GrantPermissionRule.grant(Manifest.permission.POST_NOTIFICATIONS)

    @Test
    fun a3954ShowsFirmwareBatteryAndItsCatalogModes() {
        val snapshot = a3954Snapshot()
        show(readyState(snapshot))

        composeRule.onNodeWithText(splitBrand(translateDeviceModel("SoundcoreA3954")).second).assertExists()
        composeRule.onNodeWithText(getString(R.string.sound_overview_firmware, "04.29")).assertExists()
        assertTrue(
            "the battery tiles come from the shared battery rows",
            composeRule.onAllNodes(hasContentDescription("%", substring = true)).fetchSemanticsNodes().isNotEmpty(),
        )
        composeRule.onNodeWithText(getString(R.string.sound_overview_customize)).performClick()

        waitFor(hasText("Noise canceling") and isSelectable())
        val noiseCanceling = composeRule.onNode(hasText("Noise canceling") and isSelectable())
        noiseCanceling.assertIsSelected()
        composeRule.onNode(hasText("Normal") and isSelectable()).assertExists()
        composeRule.onNode(hasText("Transparency") and isSelectable()).assertExists()
    }

    @Test
    fun a3062SubmodesFollowItsCatalogAndTheSharedModeVisibility() {
        var current by mutableStateOf(readyState(a3062Snapshot("Normal")))
        val written = mutableListOf<List<Pair<String, Value>>>()
        composeRule.setContent {
            OpenSCQ30Theme(dynamicColor = false) {
                ModularDeviceSettingsScreen(
                    pilotState = current,
                    pendingWrites = emptyMap(),
                    writeFeedback = null,
                    onBack = {},
                    onRetry = {},
                    onDisconnect = {},
                    setSettingValues = { values ->
                        written += values
                        current = current.copy(
                            view = current.view.copy(
                                revision = current.view.revision + 1,
                                connection = ModularPilotConnection.Ready(
                                    applyValues(requireReadySnapshot(current), values),
                                ),
                            ),
                        )
                    },
                )
            }
        }

        composeRule.onNodeWithText(getString(R.string.sound_overview_customize)).performClick()
        waitFor(hasText("Normal") and isSelectable())
        composeRule.onNode(hasText("Normal") and isSelectable()).assertIsSelected()
        composeRule.onNode(hasText("Noise canceling") and isSelectable()).performClick()

        composeRule.waitUntil(uiTimeoutMillis()) {
            written.isNotEmpty() && hasNode(hasTestTag("sound_setting_noiseCancelingMode"))
        }
        assertEquals(listOf("ambientSoundMode" to Value.StringValue("NoiseCanceling")), written.single())
        composeRule.onNodeWithTag("sound_setting_noiseCancelingMode").assertExists()
        // Manual strength is hidden while the confirmed sub-mode is Adaptive; the shared rule owns this.
        composeRule.onNodeWithTag("sound_setting_manualNoiseCanceling").assertDoesNotExist()
        composeRule.onNodeWithTag("sound_setting_windNoiseSuppression").assertExists()

        composeRule.runOnIdle {
            current = current.copy(
                view = current.view.copy(
                    revision = current.view.revision + 1,
                    connection = ModularPilotConnection.Ready(
                        a3062Snapshot("NoiseCanceling", noiseCancelingSubmode = "Custom"),
                    ),
                ),
            )
        }
        composeRule.onNodeWithTag("sound_setting_noiseCancelingMode").assertExists()
        composeRule.onNodeWithTag("sound_setting_manualNoiseCanceling").assertExists()
        assertEquals("the A3062 options are its own selected options", "Custom", subModeValue(current))
    }

    @Test
    fun a3062SourcesShowRememberedAndActiveStatesAndSubmitOpaqueTokens() {
        val active = ModularPilotPeer(id = 21L, connected = true)
        val remembered = ModularPilotPeer(id = 22L, connected = false)
        var current by mutableStateOf(readyState(a3062Snapshot("Normal", peers = listOf(active, remembered))))
        var pending by mutableStateOf<Map<String, PendingSettingWrite>>(emptyMap())
        val actions = mutableListOf<Pair<ModularPilotPeer, ModularPilotPeerAction>>()
        composeRule.setContent {
            OpenSCQ30Theme(dynamicColor = false) {
                ModularDeviceSettingsScreen(
                    pilotState = current,
                    pendingWrites = pending,
                    writeFeedback = null,
                    onBack = {},
                    onRetry = {},
                    onDisconnect = {},
                    setSettingValues = {},
                    onPeerAction = { _, peer, action -> actions += peer to action },
                )
            }
        }

        composeRule.onNode(hasText(getString(R.string.sound_overview_connections)) and hasClickAction())
            .performClick()
        waitFor(hasTestTag("modular_source_21"))
        composeRule.onNodeWithTag("modular_source_state_21")
            .assertTextEquals(getString(R.string.modular_source_connected))
        composeRule.onNodeWithTag("modular_source_state_22")
            .assertTextEquals(getString(R.string.modular_source_remembered))
        composeRule.onNodeWithTag("modular_source_connect_21").assertDoesNotExist()
        composeRule.onNodeWithTag("modular_source_disconnect_22").assertDoesNotExist()

        composeRule.onNodeWithTag("modular_source_disconnect_21").performClick()
        composeRule.onNodeWithTag("modular_source_connect_22").performClick()
        composeRule.onNodeWithTag("modular_source_forget_22").performClick()
        waitFor(hasTestTag("modular_source_confirm_forget_22"))
        composeRule.onNodeWithTag("modular_source_confirm_forget_22").performClick()
        composeRule.waitForIdle()
        assertEquals(
            listOf(
                active to ModularPilotPeerAction.DISCONNECT,
                remembered to ModularPilotPeerAction.CONNECT,
                remembered to ModularPilotPeerAction.FORGET,
            ),
            actions,
        )

        // A pending action and a read-only connection both disable the source controls.
        composeRule.runOnIdle {
            pending = mapOf("dualConnectionsDevices" to PendingSettingWrite(Value.BoolValue(true), 1))
        }
        composeRule.waitForIdle()
        composeRule.onNodeWithTag("modular_source_disconnect_21").assertIsNotEnabled()
        composeRule.onNodeWithTag("modular_source_forget_22").assertIsNotEnabled()
        composeRule.runOnIdle {
            pending = emptyMap()
            val snapshot = requireReadySnapshot(current)
            current = ModularPilotState(
                sequence = current.sequence + 1,
                view = ModularPilotView(
                    revision = current.view.revision + 1,
                    generation = current.view.generation,
                    connection = ModularPilotConnection.Reconnecting(snapshot, disconnectedFailure()),
                ),
                sessionToken = current.sessionToken,
            )
        }
        composeRule.waitForIdle()
        composeRule.onNodeWithTag("modular_source_disconnect_21").assertIsNotEnabled()
        composeRule.onNodeWithTag("modular_source_forget_22").assertIsNotEnabled()

        // The last confirmed snapshot and its opaque sources stay visible but read-only after the link
        // fails; the production bridge now retains that list through the service's projection cache.
        composeRule.runOnIdle {
            current = current.copy(
                sequence = current.sequence + 1,
                view = current.view.copy(
                    revision = current.view.revision + 1,
                    connection = ModularPilotConnection.Failed(
                        disconnectedFailure(),
                        lastConfirmed = a3062Snapshot("Normal", peers = listOf(active, remembered)),
                    ),
                ),
            )
        }
        composeRule.waitForIdle()
        composeRule.onNodeWithTag("modular_source_disconnect_21").assertIsNotEnabled()
        composeRule.onNodeWithTag("modular_source_connect_22").assertIsNotEnabled()
        composeRule.onNodeWithTag("modular_source_forget_22").assertIsNotEnabled()
    }

    @Test
    fun anIncompleteSourceReadShowsReconnectEvenWithoutAConfirmedList() {
        val source = ModularPilotPeer(id = 21L, connected = true)
        val snapshot = a3062Snapshot("Normal", peers = listOf(source))
        val initial = readyState(snapshot)
        var current by mutableStateOf(
            initial.copy(
                view = initial.view.copy(
                    connection = ModularPilotConnection.Ready(snapshot.copy(peers = null)),
                    peerReadRequiresReconnect = true,
                ),
            ),
        )
        var retries = 0
        composeRule.setContent {
            OpenSCQ30Theme(dynamicColor = false) {
                ModularDeviceSettingsScreen(
                    pilotState = current,
                    pendingWrites = emptyMap(),
                    writeFeedback = null,
                    onBack = {},
                    onRetry = { retries++ },
                    onDisconnect = {},
                    setSettingValues = {},
                )
            }
        }
        composeRule.onNode(hasText(getString(R.string.sound_overview_connections)) and hasClickAction())
            .performClick()
        waitFor(hasTestTag("modular_sources_reconnect"))
        composeRule.onNodeWithTag("modular_sources_refresh").assertDoesNotExist()
        composeRule.onNodeWithTag("modular_sources_reconnect").performScrollTo().performClick()
        composeRule.runOnIdle {
            assertEquals(1, retries)
            current = initial.copy(
                sequence = initial.sequence + 1,
                view = initial.view.copy(
                    revision = initial.view.revision + 1,
                    generation = initial.view.generation + 1,
                ),
            )
        }
        waitFor(hasTestTag("modular_sources_refresh"))
        composeRule.onNodeWithTag("modular_sources_reconnect").assertDoesNotExist()
        composeRule.onNodeWithTag("modular_source_disconnect_21").assertIsEnabled()
        composeRule.onNodeWithTag("modular_source_forget_21").assertIsEnabled()
    }

    @Test
    fun aReconnectingSessionExplainsTheInterruptedControlAndOffersReconnect() {
        var current by mutableStateOf(readyState(a3062Snapshot("Normal")))
        var retries = 0
        composeRule.setContent {
            OpenSCQ30Theme(dynamicColor = false) {
                ModularDeviceSettingsScreen(
                    pilotState = current,
                    pendingWrites = emptyMap(),
                    writeFeedback = null,
                    onBack = {},
                    onRetry = { retries++ },
                    onDisconnect = {},
                    setSettingValues = {},
                )
            }
        }
        composeRule.runOnIdle {
            current = current.copy(
                sequence = current.sequence + 1,
                view = current.view.copy(
                    revision = current.view.revision + 1,
                    connection = ModularPilotConnection.Reconnecting(
                        requireReadySnapshot(current),
                        disconnectedFailure(),
                    ),
                ),
            )
        }
        waitFor(hasTestTag("modular_reconnecting_banner"))
        composeRule.onNodeWithTag("modular_reconnecting_detail").assertTextEquals(
            getString(R.string.modular_reconnecting_detail),
        )
        composeRule.onNodeWithTag("modular_reconnecting_reason").assertExists()
        composeRule.onNodeWithTag("modular_reconnecting_cause").assertTextEquals(
            getString(R.string.modular_pilot_failure_disconnected),
        )
        composeRule.onNodeWithTag("modular_reconnecting_reconnect").assertExists()
        assertEquals(
            "the reconnecting banner offers exactly one reconnect button",
            1,
            composeRule.onAllNodesWithTag("modular_reconnecting_retry").fetchSemanticsNodes().size,
        )
        composeRule.onNodeWithTag("modular_reconnecting_retry").performClick()
        assertEquals(1, retries)
    }

    @Test
    fun namedSourcesIdentifyThisPhoneAndWarnBeforeTheControllingSourceIsDisconnected() {
        val phone = ModularPilotPeer(
            id = 21L,
            connected = true,
            controlsThisDevice = true,
            sourceName = "Pixel 8 Pro",
        )
        val desktop = ModularPilotPeer(
            id = 22L,
            connected = true,
            controlsThisDevice = false,
            sourceName = "Desktop",
        )
        var current by mutableStateOf(readyState(a3062Snapshot("Normal", peers = listOf(phone, desktop))))
        val actions = mutableListOf<Pair<ModularPilotPeer, ModularPilotPeerAction>>()
        var retries = 0
        composeRule.setContent {
            OpenSCQ30Theme(dynamicColor = false) {
                ModularDeviceSettingsScreen(
                    pilotState = current,
                    pendingWrites = emptyMap(),
                    writeFeedback = null,
                    onBack = {},
                    onRetry = { retries++ },
                    onDisconnect = {},
                    setSettingValues = {},
                    onPeerAction = { _, peer, action -> actions += peer to action },
                )
            }
        }
        composeRule.onNode(hasText(getString(R.string.sound_overview_connections)) and hasClickAction())
            .performClick()
        waitFor(hasTestTag("modular_source_21"))

        composeRule.onNodeWithText("Pixel 8 Pro").assertExists()
        composeRule.onNodeWithText("Desktop").assertExists()
        composeRule.onNodeWithTag("modular_source_controls_21").assertTextEquals(
            getString(R.string.modular_source_controls_this_device),
        )
        composeRule.onNodeWithTag("modular_source_controls_22").assertDoesNotExist()
        composeRule.onNodeWithTag("modular_source_current_control_hint").assertExists()
        composeRule.onNodeWithTag("modular_source_forget_21").assertIsEnabled()
        composeRule.onNodeWithTag("modular_source_forget_22").assertIsEnabled()

        // Disconnecting an ordinary second source does not interrupt control and needs no warning.
        composeRule.onNodeWithTag("modular_source_disconnect_22").performClick()
        assertEquals(listOf(desktop to ModularPilotPeerAction.DISCONNECT), actions)

        // Cancelling the current source's warning sends nothing; confirming sends exactly its token.
        composeRule.onNodeWithTag("modular_source_disconnect_21").performClick()
        waitFor(hasTestTag("modular_source_confirm_disconnect_current_21"))
        composeRule.onNodeWithText(getString(R.string.cancel)).performClick()
        composeRule.waitForIdle()
        assertEquals(1, actions.size)
        composeRule.onNodeWithTag("modular_source_disconnect_21").performClick()
        waitFor(hasTestTag("modular_source_confirm_disconnect_current_21"))
        composeRule.onNodeWithTag("modular_source_confirm_disconnect_current_21").performClick()
        composeRule.waitForIdle()
        assertEquals(
            listOf(desktop to ModularPilotPeerAction.DISCONNECT, phone to ModularPilotPeerAction.DISCONNECT),
            actions,
        )
    }

    @Test
    fun unresolvedControlIdentityWarnsBeforeDisconnectingASource() {
        val active = ModularPilotPeer(
            id = 23L,
            connected = true,
            controlsThisDevice = null,
            sourceName = "Pixel 9",
        )
        val state = readyState(a3062Snapshot("Normal", peers = listOf(active)))
        val actions = mutableListOf<Pair<ModularPilotPeer, ModularPilotPeerAction>>()
        composeRule.setContent {
            OpenSCQ30Theme(dynamicColor = false) {
                ModularDeviceSettingsScreen(
                    pilotState = state,
                    pendingWrites = emptyMap(),
                    writeFeedback = null,
                    onBack = {},
                    onRetry = {},
                    onDisconnect = {},
                    setSettingValues = {},
                    onPeerAction = { _, peer, action -> actions += peer to action },
                )
            }
        }
        composeRule.onNode(hasText(getString(R.string.sound_overview_connections)) and hasClickAction())
            .performClick()
        waitFor(hasTestTag("modular_source_23"))

        composeRule.onNodeWithTag("modular_source_disconnect_23").performClick()
        waitFor(hasText(getString(R.string.modular_source_disconnect_unresolved_title)))
        composeRule.onNodeWithText(getString(R.string.modular_source_disconnect_unresolved_text)).assertExists()
        composeRule.onNodeWithText(getString(R.string.cancel)).performClick()
        composeRule.waitForIdle()
        assertEquals(emptyList<Pair<ModularPilotPeer, ModularPilotPeerAction>>(), actions)

        composeRule.onNodeWithTag("modular_source_disconnect_23").performClick()
        waitFor(hasTestTag("modular_source_confirm_disconnect_current_23"))
        composeRule.onNodeWithTag("modular_source_confirm_disconnect_current_23").performClick()
        composeRule.waitForIdle()
        assertEquals(listOf(active to ModularPilotPeerAction.DISCONNECT), actions)
    }

    @Test
    fun duplicateActiveSourcesNeverBothShowThisPhone() {
        val first = ModularPilotPeer(
            id = 41L,
            connected = true,
            controlsThisDevice = true,
            sourceName = "SamePhone",
        )
        val second = ModularPilotPeer(
            id = 42L,
            connected = true,
            controlsThisDevice = true,
            sourceName = "SamePhone",
        )
        val state = readyState(a3062Snapshot("Normal", peers = listOf(first, second)))
        val actions = mutableListOf<Pair<ModularPilotPeer, ModularPilotPeerAction>>()
        composeRule.setContent {
            OpenSCQ30Theme(dynamicColor = false) {
                ModularDeviceSettingsScreen(
                    pilotState = state,
                    pendingWrites = emptyMap(),
                    writeFeedback = null,
                    onBack = {},
                    onRetry = {},
                    onDisconnect = {},
                    setSettingValues = {},
                    onPeerAction = { _, peer, action -> actions += peer to action },
                )
            }
        }
        composeRule.onNode(hasText(getString(R.string.sound_overview_connections)) and hasClickAction())
            .performClick()
        waitFor(hasTestTag("modular_source_41"))

        assertTrue(
            "duplicate active claims never both render as the controlling phone",
            composeRule.onAllNodesWithText(getString(R.string.modular_source_this_phone))
                .fetchSemanticsNodes().isEmpty(),
        )
        composeRule.onNodeWithText(getString(R.string.modular_source_label, 1)).assertExists()
        composeRule.onNodeWithText(getString(R.string.modular_source_label, 2)).assertExists()
        composeRule.onNodeWithTag("modular_source_controls_41").assertDoesNotExist()
        composeRule.onNodeWithTag("modular_source_controls_42").assertDoesNotExist()

        // The ambiguous rows warn before Disconnect instead of trusting either claim.
        composeRule.onNodeWithTag("modular_source_disconnect_41").performClick()
        waitFor(hasText(getString(R.string.modular_source_disconnect_unresolved_title)))
        composeRule.onNodeWithText(getString(R.string.cancel)).performClick()
        composeRule.waitForIdle()
        assertEquals(emptyList<Pair<ModularPilotPeer, ModularPilotPeerAction>>(), actions)
    }

    @Test
    fun fallbackOrdinalsStayWithTheirTokensAcrossLeavingAndReturning() {
        val first = ModularPilotPeer(id = 61L, connected = true, sourceName = "Same")
        val second = ModularPilotPeer(id = 62L, connected = false, sourceName = "Same")
        var current by mutableStateOf(readyState(a3062Snapshot("Normal", peers = listOf(first, second))))
        composeRule.setContent {
            OpenSCQ30Theme(dynamicColor = false) {
                ModularDeviceSettingsScreen(
                    pilotState = current,
                    pendingWrites = emptyMap(),
                    writeFeedback = null,
                    onBack = {},
                    onRetry = {},
                    onDisconnect = {},
                    setSettingValues = {},
                )
            }
        }
        fun assertFallbackButton(id: Long, ordinal: Int) {
            val expected = "${getString(R.string.modular_source_forget)}, " +
                getString(R.string.modular_source_label, ordinal)
            composeRule.onNode(
                hasTestTag("modular_source_forget_$id") and hasContentDescription(expected),
            ).assertExists()
        }

        composeRule.onNode(hasText(getString(R.string.sound_overview_connections)) and hasClickAction())
            .performClick()
        waitFor(hasTestTag("modular_source_61"))
        assertFallbackButton(61L, 1)
        assertFallbackButton(62L, 2)

        composeRule.onNodeWithContentDescription(getString(R.string.back)).performClick()
        waitFor(hasText(getString(R.string.sound_overview_connections)) and hasClickAction())
        composeRule.waitForIdle()
        // Reorder the confirmed list while the Connections destination is out of composition.
        composeRule.runOnIdle {
            current = current.copy(
                sequence = current.sequence + 1,
                view = current.view.copy(
                    revision = current.view.revision + 1,
                    connection = ModularPilotConnection.Ready(
                        a3062Snapshot("Normal", peers = listOf(second, first)),
                    ),
                ),
            )
        }
        composeRule.onNode(hasText(getString(R.string.sound_overview_connections)) and hasClickAction())
            .performClick()
        waitFor(hasTestTag("modular_source_61"))
        assertFallbackButton(61L, 1)
        assertFallbackButton(62L, 2)
    }

    @Test
    fun changingTheSourceListInvalidatesAnOpenDisconnectWarning() {
        val active = ModularPilotPeer(
            id = 31L,
            connected = true,
            controlsThisDevice = null,
            sourceName = "Pixel 9",
        )
        val added = ModularPilotPeer(
            id = 32L,
            connected = true,
            controlsThisDevice = false,
            sourceName = "Desktop",
        )
        var current by mutableStateOf(readyState(a3062Snapshot("Normal", peers = listOf(active))))
        val actions = mutableListOf<Pair<ModularPilotPeer, ModularPilotPeerAction>>()
        composeRule.setContent {
            OpenSCQ30Theme(dynamicColor = false) {
                ModularDeviceSettingsScreen(
                    pilotState = current,
                    pendingWrites = emptyMap(),
                    writeFeedback = null,
                    onBack = {},
                    onRetry = {},
                    onDisconnect = {},
                    setSettingValues = {},
                    onPeerAction = { _, peer, action -> actions += peer to action },
                )
            }
        }
        composeRule.onNode(hasText(getString(R.string.sound_overview_connections)) and hasClickAction())
            .performClick()
        waitFor(hasTestTag("modular_source_31"))
        composeRule.onNodeWithTag("modular_source_disconnect_31").performClick()
        waitFor(hasTestTag("modular_source_confirm_disconnect_current_31"))

        // The confirmed list changes while the warning is open: the old action is invalidated.
        composeRule.runOnIdle {
            current = current.copy(
                sequence = current.sequence + 1,
                view = current.view.copy(
                    revision = current.view.revision + 1,
                    connection = ModularPilotConnection.Ready(
                        a3062Snapshot("Normal", peers = listOf(active, added)),
                    ),
                ),
            )
        }
        composeRule.waitForIdle()
        composeRule.onNodeWithTag("modular_source_confirm_disconnect_current_31").assertDoesNotExist()
        assertEquals(emptyList<Pair<ModularPilotPeer, ModularPilotPeerAction>>(), actions)

        // A fresh choice from the current list works again.
        composeRule.onNodeWithTag("modular_source_disconnect_31").performClick()
        waitFor(hasTestTag("modular_source_confirm_disconnect_current_31"))
        composeRule.onNodeWithTag("modular_source_confirm_disconnect_current_31").performClick()
        composeRule.waitForIdle()
        assertEquals(listOf(active to ModularPilotPeerAction.DISCONNECT), actions)
    }

    @Test
    fun a3949ShowsNoForeignModeOrLdacAndKeepsItsCurveReadOnly() {
        show(readyState(a3949Snapshot()))

        composeRule.onNodeWithText(splitBrand(translateDeviceModel("SoundcoreA3949")).second).assertExists()
        composeRule.onNodeWithText(getString(R.string.sound_overview_firmware, "01.20")).assertExists()
        assertTrue(
            "the P20i family has no sound-mode heading",
            composeRule.onAllNodesWithText(getString(R.string.sound_overview_sound_mode))
                .fetchSemanticsNodes().isEmpty(),
        )
        assertTrue(
            "the P20i family has no noise-canceling option",
            composeRule.onAllNodesWithText("Noise canceling").fetchSemanticsNodes().isEmpty(),
        )
        assertTrue(
            "the P20i family has no LDAC row",
            composeRule.onAllNodesWithText(translateSettingId("ldac")).fetchSemanticsNodes().isEmpty(),
        )
        composeRule.onNode(hasText(getString(R.string.equalizer)) and hasClickAction())
            .performScrollTo().performClick()

        waitFor(hasTestTag("sound_setting_volumeAdjustments"))
        composeRule.onNodeWithTag("sound_setting_volumeAdjustments").performScrollTo().assertExists()
        composeRule.onNodeWithText(getString(R.string.setting_availability_model_without_write)).assertExists()
        composeRule.onNodeWithTag("sound_setting_presetEqualizerProfile").assertExists()
        composeRule.onNodeWithTag("sound_setting_noiseCancelingMode").assertDoesNotExist()
        composeRule.onNodeWithTag("sound_setting_ldac").assertDoesNotExist()
        assertTrue(
            "the local profile import action lives on the dedicated profiles page, not inline in the equalizer editor",
            composeRule.onAllNodesWithText(translateSettingId("importCustomEqualizerProfiles"))
                .fetchSemanticsNodes().isEmpty(),
        )
    }

    @Test
    fun equalizerPageShowsItsFactoryProfilesAndBandsFromTheCatalogAndPublishesALiveBandChange() {
        var current by mutableStateOf(readyState(a3954EqualizerSnapshot()))
        val written = mutableListOf<List<Pair<String, Value>>>()
        val live = mutableListOf<List<Short>>()
        composeRule.setContent {
            OpenSCQ30Theme(dynamicColor = false) {
                ModularDeviceSettingsScreen(
                    pilotState = current,
                    pendingWrites = emptyMap(),
                    writeFeedback = null,
                    onBack = {},
                    onRetry = {},
                    onDisconnect = {},
                    setSettingValues = { values -> written += values },
                    setLiveEqualizer = { values -> live += values },
                )
            }
        }

        composeRule.onNode(hasText(getString(R.string.equalizer)) and hasClickAction())
            .performScrollTo().performClick()
        waitFor(hasTestTag("sound_setting_volumeAdjustments"))
        composeRule.onNodeWithText(getString(R.string.sound_profile_band_count, 8)).assertExists()
        composeRule.onNodeWithTag("modular_eq_preset_Acoustic").assertExists().performScrollTo().performClick()
        composeRule.waitUntil(uiTimeoutMillis()) { written.isNotEmpty() }
        assertEquals(
            listOf("presetEqualizerProfile" to Value.StringValue("Acoustic")),
            written.single(),
        )

        val firstBand = getString(
            R.string.sound_profile_band_accessibility,
            getString(R.string.hz, 100),
            "0",
        )
        composeRule.onNodeWithContentDescription(firstBand)
            .performSemanticsAction(SemanticsActions.SetProgress) { setProgress -> setProgress(60f) }
        composeRule.waitUntil(uiTimeoutMillis()) { live.isNotEmpty() && written.size > 1 }
        assertEquals(60.toShort(), live.last().first())
        assertEquals(
            listOf(
                "volumeAdjustments" to Value.I16VecValue(listOf(60, 0, 0, 0, 0, 0, 0, 0)),
            ),
            written.last(),
        )
        current = current.copy(
            view = current.view.copy(
                revision = current.view.revision + 1,
                connection = ModularPilotConnection.Ready(a3954EqualizerSnapshot(firstBand = 60)),
            ),
        )
    }

    @Test
    fun factoryEqualizerProfilesStayOnOneHorizontalRowAndRevealTheSelectedChip() {
        val profiles = List(22) { "Preset$it" }
        val localizedNames = List(22) { index ->
            when (index) {
                0 -> "Soundcore Signature with a deliberately long localized profile name"
                21 -> "Последний длинный заводской профиль для проверки прокрутки"
                else -> "Factory equalizer profile ${index + 1} with a long name"
            }
        }
        fun snapshotsWithSelected(selected: String): ModularPilotSnapshot = a3954EqualizerSnapshot(
            profiles = profiles,
            localizedNames = localizedNames,
            presetValue = selected,
        )

        var current by mutableStateOf(readyState(snapshotsWithSelected(profiles.last())))
        val written = mutableListOf<List<Pair<String, Value>>>()
        composeRule.setContent {
            OpenSCQ30Theme(dynamicColor = false) {
                ModularDeviceSettingsScreen(
                    pilotState = current,
                    pendingWrites = emptyMap(),
                    writeFeedback = null,
                    onBack = {},
                    onRetry = {},
                    onDisconnect = {},
                    setSettingValues = { values -> written += values },
                )
            }
        }
        composeRule.onNode(hasText(getString(R.string.equalizer)) and hasClickAction())
            .performScrollTo().performClick()
        waitFor(hasTestTag("modular_eq_presets_row"))

        // Entering with the last profile selected scrolls it into view instead of wrapping the chips.
        composeRule.waitUntil(uiTimeoutMillis()) {
            runCatching {
                composeRule.onNodeWithTag("modular_eq_preset_${profiles.last()}").assertIsDisplayed()
                assertSelectedPresetClearOfHorizontalEdgeFades(profiles.last())
            }.isSuccess
        }
        composeRule.onNodeWithTag("modular_eq_preset_${profiles.last()}").assertIsSelected()
        assertSelectedPresetClearOfHorizontalEdgeFades(profiles.last())
        val row = composeRule.onNodeWithTag("modular_eq_presets_row").fetchSemanticsNode()
        val chips = profiles.map {
            composeRule.onNodeWithTag("modular_eq_preset_$it").fetchSemanticsNode()
        }
        val top = chips.first().positionInRoot.y
        val height = chips.first().size.height
        assertTrue(
            "all factory profile chips share one row",
            chips.all { it.positionInRoot.y == top && it.size.height == height },
        )
        assertEquals("the row is exactly one chip high", height, row.size.height)

        // Changing the confirmed selection from outside the row reveals the newly selected middle and first chips.
        composeRule.runOnIdle {
            current = current.copy(
                view = current.view.copy(
                    revision = current.view.revision + 1,
                    connection = ModularPilotConnection.Ready(snapshotsWithSelected(profiles[10])),
                ),
            )
        }
        composeRule.waitUntil(uiTimeoutMillis()) {
            runCatching {
                composeRule.onNodeWithTag("modular_eq_preset_${profiles[10]}").assertIsDisplayed()
                assertSelectedPresetClearOfHorizontalEdgeFades(profiles[10])
            }.isSuccess
        }
        composeRule.onNodeWithTag("modular_eq_preset_${profiles[10]}").assertIsSelected()
        assertSelectedPresetClearOfHorizontalEdgeFades(profiles[10])

        composeRule.runOnIdle {
            current = current.copy(
                view = current.view.copy(
                    revision = current.view.revision + 1,
                    connection = ModularPilotConnection.Ready(snapshotsWithSelected(profiles.first())),
                ),
            )
        }
        composeRule.waitUntil(uiTimeoutMillis()) {
            runCatching {
                composeRule.onNodeWithTag("modular_eq_preset_${profiles.first()}").assertIsDisplayed()
                assertSelectedPresetClearOfHorizontalEdgeFades(profiles.first())
            }.isSuccess
        }
        composeRule.onNodeWithTag("modular_eq_preset_${profiles.first()}").assertIsSelected()
        assertSelectedPresetClearOfHorizontalEdgeFades(profiles.first())

        composeRule.onNodeWithTag("modular_eq_preset_${profiles.last()}").performScrollTo().performClick()
        composeRule.waitUntil(uiTimeoutMillis()) { written.size == 1 }
        assertEquals(
            listOf("presetEqualizerProfile" to Value.StringValue(profiles.last())),
            written.single(),
        )
        composeRule.waitForIdle()
        assertEquals("selecting a profile sends exactly one typed write", 1, written.size)
        val scrolledChips = profiles.map {
            composeRule.onNodeWithTag("modular_eq_preset_$it").fetchSemanticsNode()
        }
        assertTrue(
            "horizontal scrolling keeps every chip on the same single row",
            scrolledChips.all { it.positionInRoot.y == top && it.size.height == height },
        )
    }

    @Test
    fun factoryEqualizerProfilesRespectRtlEdgeFadesAndKeepSelectionClear() {
        val profiles = List(22) { "Preset$it" }
        val localizedNames = List(22) { index ->
            if (index == 0) {
                "Right to left start profile with a deliberately long localized name"
            } else {
                "Профиль эквалайзера ${index + 1} с длинным названием"
            }
        }
        fun snapshotsWithSelected(selected: String): ModularPilotSnapshot = a3954EqualizerSnapshot(
            profiles = profiles,
            localizedNames = localizedNames,
            presetValue = selected,
        )

        var current by mutableStateOf(readyState(snapshotsWithSelected(profiles.first())))
        val written = mutableListOf<List<Pair<String, Value>>>()
        composeRule.setContent {
            CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Rtl) {
                OpenSCQ30Theme(dynamicColor = false) {
                    ModularDeviceSettingsScreen(
                        pilotState = current,
                        pendingWrites = emptyMap(),
                        writeFeedback = null,
                        onBack = {},
                        onRetry = {},
                        onDisconnect = {},
                        setSettingValues = { values -> written += values },
                    )
                }
            }
        }
        composeRule.onNode(hasText(getString(R.string.equalizer)) and hasClickAction())
            .performScrollTo().performClick()
        waitFor(hasTestTag("modular_eq_presets_row"))

        composeRule.waitUntil(uiTimeoutMillis()) {
            runCatching {
                composeRule.onNodeWithTag("modular_eq_preset_${profiles.first()}").assertIsDisplayed()
                assertSelectedPresetClearOfHorizontalEdgeFades(profiles.first())
            }.isSuccess
        }
        composeRule.onNodeWithTag("modular_eq_preset_${profiles.first()}").assertIsSelected()
        assertSelectedPresetClearOfHorizontalEdgeFades(profiles.first())
        val chips = profiles.map {
            composeRule.onNodeWithTag("modular_eq_preset_$it").fetchSemanticsNode()
        }
        val top = chips.first().positionInRoot.y
        val height = chips.first().size.height
        assertTrue(
            "RTL factory profile chips share one row",
            chips.all { it.positionInRoot.y == top && it.size.height == height },
        )

        composeRule.runOnIdle {
            current = current.copy(
                view = current.view.copy(
                    revision = current.view.revision + 1,
                    connection = ModularPilotConnection.Ready(snapshotsWithSelected(profiles.last())),
                ),
            )
        }
        composeRule.waitUntil(uiTimeoutMillis()) {
            runCatching {
                composeRule.onNodeWithTag("modular_eq_preset_${profiles.last()}").assertIsDisplayed()
                assertSelectedPresetClearOfHorizontalEdgeFades(profiles.last())
            }.isSuccess
        }
        composeRule.onNodeWithTag("modular_eq_preset_${profiles.last()}").assertIsSelected()
        assertSelectedPresetClearOfHorizontalEdgeFades(profiles.last())

        composeRule.onNodeWithTag("modular_eq_preset_${profiles.first()}").performScrollTo().performClick()
        composeRule.waitUntil(uiTimeoutMillis()) { written.size == 1 }
        assertEquals(
            listOf("presetEqualizerProfile" to Value.StringValue(profiles.first())),
            written.single(),
        )
        composeRule.waitForIdle()
        assertEquals("an RTL profile click sends exactly one typed write", 1, written.size)
        val scrolledChips = profiles.map {
            composeRule.onNodeWithTag("modular_eq_preset_$it").fetchSemanticsNode()
        }
        assertTrue(
            "RTL horizontal scrolling keeps every chip on the same single row",
            scrolledChips.all { it.positionInRoot.y == top && it.size.height == height },
        )
    }

    @Test
    fun factoryEqualizerProfilesStayOneRowOnANarrowLargeFontLayout() {
        val profiles = List(22) { "Preset$it" }
        val localizedNames = List(22) { index ->
            "Очень длинное локализованное название заводского профиля эквалайзера номер ${index + 1}"
        }
        var current by mutableStateOf(
            readyState(
                a3954EqualizerSnapshot(
                    profiles = profiles,
                    localizedNames = localizedNames,
                    presetValue = profiles.last(),
                ),
            ),
        )
        val written = mutableListOf<List<Pair<String, Value>>>()
        composeRule.setContent {
            val base = LocalDensity.current
            CompositionLocalProvider(LocalDensity provides Density(base.density, 2f)) {
                OpenSCQ30Theme(dynamicColor = false) {
                    Box(Modifier.width(280.dp)) {
                        ModularDeviceSettingsScreen(
                            pilotState = current,
                            pendingWrites = emptyMap(),
                            writeFeedback = null,
                            onBack = {},
                            onRetry = {},
                            onDisconnect = {},
                            setSettingValues = { values -> written += values },
                        )
                    }
                }
            }
        }
        composeRule.onNode(hasText(getString(R.string.equalizer)) and hasClickAction())
            .performScrollTo().performClick()
        waitFor(hasTestTag("modular_eq_presets_row"))
        composeRule.waitUntil(uiTimeoutMillis()) {
            runCatching {
                composeRule.onNodeWithTag("modular_eq_preset_${profiles.last()}").assertIsDisplayed()
                assertSelectedPresetClearOfHorizontalEdgeFades(profiles.last())
            }.isSuccess
        }
        composeRule.onNodeWithTag("modular_eq_preset_${profiles.last()}").assertIsSelected()
        assertSelectedPresetClearOfHorizontalEdgeFades(profiles.last())
        val row = composeRule.onNodeWithTag("modular_eq_presets_row").fetchSemanticsNode()
        val chips = profiles.map {
            composeRule.onNodeWithTag("modular_eq_preset_$it").fetchSemanticsNode()
        }
        val top = chips.first().positionInRoot.y
        val height = chips.first().size.height
        assertTrue(
            "narrow large-font factory profile chips share one row",
            chips.all { it.positionInRoot.y == top && it.size.height == height },
        )
        assertEquals("the narrow row is exactly one chip high", height, row.size.height)
    }

    @Test
    fun equalizerNumericEntryAndResetPublishTypedCurveWrites() {
        val written = mutableListOf<List<Pair<String, Value>>>()
        composeRule.setContent {
            OpenSCQ30Theme(dynamicColor = false) {
                ModularDeviceSettingsScreen(
                    pilotState = readyState(a3954EqualizerSnapshot(firstBand = 30)),
                    pendingWrites = emptyMap(),
                    writeFeedback = null,
                    onBack = {},
                    onRetry = {},
                    onDisconnect = {},
                    setSettingValues = { values -> written += values },
                )
            }
        }

        composeRule.onNode(hasText(getString(R.string.equalizer)) and hasClickAction())
            .performScrollTo().performClick()
        waitFor(hasTestTag("sound_setting_volumeAdjustments"))
        composeRule.onNodeWithText(getString(R.string.sound_profile_enter_values))
            .performScrollTo().performClick()
        waitFor(hasText(getString(R.string.sound_profile_precise_title)))
        composeRule.onAllNodes(hasSetTextAction())[0].performTextReplacement("3.0")
        composeRule.onNodeWithText(getString(R.string.sound_profile_apply)).performClick()
        composeRule.waitUntil(uiTimeoutMillis()) { written.isNotEmpty() }
        assertEquals(
            listOf("volumeAdjustments" to Value.I16VecValue(listOf(30, 0, 0, 0, 0, 0, 0, 0))),
            written.single(),
        )

        composeRule.onNodeWithText(getString(R.string.sound_profile_reset))
            .performScrollTo().performClick()
        composeRule.waitUntil(uiTimeoutMillis()) { written.size > 1 }
        assertEquals(
            listOf("volumeAdjustments" to Value.I16VecValue(listOf(0, 0, 0, 0, 0, 0, 0, 0))),
            written.last(),
        )
    }

    @Test
    fun equalizerPendingAndAcceptedValuesNeverReplaceTheConfirmedCurve() {
        var current by mutableStateOf(readyState(a3954EqualizerSnapshot(firstBand = 0)))
        var pending by mutableStateOf<Map<String, PendingSettingWrite>>(emptyMap())
        var feedback by mutableStateOf<ModularSettingWriteFeedback?>(null)
        composeRule.setContent {
            OpenSCQ30Theme(dynamicColor = false) {
                ModularDeviceSettingsScreen(
                    pilotState = current,
                    pendingWrites = pending,
                    writeFeedback = feedback,
                    onBack = {},
                    onRetry = {},
                    onDisconnect = {},
                    setSettingValues = {},
                )
            }
        }
        composeRule.onNode(hasText(getString(R.string.equalizer)) and hasClickAction())
            .performScrollTo().performClick()
        waitFor(hasTestTag("sound_setting_volumeAdjustments"))
        val zeroBand = getString(
            R.string.sound_profile_band_accessibility,
            getString(R.string.hz, 100),
            "0",
        )
        val pendingBand = getString(
            R.string.sound_profile_band_accessibility,
            getString(R.string.hz, 100),
            "6",
        )
        composeRule.onNodeWithContentDescription(zeroBand).assertExists()

        // The requested curve is shown only as a pending marker; the controls lock while it is in flight.
        composeRule.runOnIdle {
            pending = mapOf(
                "volumeAdjustments" to PendingSettingWrite(
                    Value.I16VecValue(listOf(60, 0, 0, 0, 0, 0, 0, 0)),
                    1,
                ),
            )
        }
        waitFor(hasText(getString(R.string.modular_write_pending)))
        composeRule.onNodeWithContentDescription(pendingBand).assertExists()
        composeRule.onNodeWithContentDescription(zeroBand).assertDoesNotExist()
        assertTrue(
            "a pending write in a Ready connection is not shown as a connection read-only state",
            composeRule.onAllNodesWithText(getString(R.string.sound_profile_connection_read_only))
                .fetchSemanticsNodes().isEmpty(),
        )
        composeRule.onNodeWithText(getString(R.string.sound_profile_enter_values))
            .assertExists().assertIsNotEnabled()

        // Accepted is an acknowledgement, not a confirmation: the confirmed curve stays 0.
        composeRule.runOnIdle {
            pending = emptyMap()
            feedback = ModularSettingWriteFeedback(
                settingId = "volumeAdjustments",
                outcome = ModularPilotWriteOutcome.Accepted(a3954EqualizerSnapshot(firstBand = 60)),
            )
        }
        waitFor(hasText(getString(R.string.modular_write_accepted_unconfirmed)))
        composeRule.onNodeWithContentDescription(zeroBand).assertExists()
        composeRule.onNodeWithContentDescription(pendingBand).assertDoesNotExist()

        // Applied arrives together with the fresh confirmed snapshot and only then shows the new curve.
        composeRule.runOnIdle {
            current = readyState(
                a3954EqualizerSnapshot(firstBand = 60),
                sequence = 11,
                revision = 4,
                token = 3,
            )
            feedback = ModularSettingWriteFeedback(
                settingId = "volumeAdjustments",
                outcome = ModularPilotWriteOutcome.Applied(a3954EqualizerSnapshot(firstBand = 60)),
            )
        }
        waitFor(hasText(getString(R.string.modular_write_applied_confirmed)))
        composeRule.onNodeWithContentDescription(pendingBand).assertExists()
        composeRule.onNodeWithContentDescription(zeroBand).assertDoesNotExist()
        composeRule.onNodeWithText(getString(R.string.sound_profile_enter_values)).assertIsEnabled()

        // Only a connection that is really not Ready shows the reconnect read-only wording.
        composeRule.runOnIdle {
            current = current.copy(
                view = current.view.copy(
                    connection = ModularPilotConnection.Reconnecting(
                        lastConfirmed = a3954EqualizerSnapshot(firstBand = 60),
                        failure = ModularPilotFailure.Transport(
                            ModularPilotIoStage.RECEIVE,
                            ModularPilotTransportFailure.DISCONNECTED,
                        ),
                    ),
                ),
            )
            feedback = null
        }
        waitFor(hasText(getString(R.string.sound_profile_connection_read_only)))
        composeRule.onNodeWithText(getString(R.string.sound_profile_enter_values)).assertDoesNotExist()
    }

    @Test
    fun unavailableEqualizerShowsTheSharedReasonAndDisablesItsFactoryPresets() {
        val bands = listOf<UShort>(100u, 200u, 400u, 800u, 1600u, 3200u, 6400u, 12800u)
        val profiles = listOf("SoundcoreSignature", "Acoustic")
        val snapshot = snapshot(
            model = "A3949",
            firmware = "01.20",
            battery = ModularPilotBattery(device = null, left = 80, right = 79, case = null),
            catalog = listOf(
                info("firmwareVersionLeft", "deviceInformation", "01.20"),
                ModularPilotCatalogEntry(
                    settingId = "presetEqualizerProfile",
                    category = "equalizer",
                    kind = ModularPilotSettingKind.CONTROL,
                    setting = Setting.PresetEqualizerProfileSelect(
                        equalizer = Equalizer(bands, 1, (-120).toShort(), 134.toShort()),
                        select = Select(profiles, profiles),
                        presets = listOf(List(8) { 0.toShort() }, listOf(40, 10, 20, 20, 40, 40, 40, 20)),
                        value = "SoundcoreSignature",
                    ),
                    availability = ModularPilotAvailability.Unavailable(
                        ModularPilotAvailabilityReason.REQUIRES_BOTH_EARBUDS,
                    ),
                ),
            ),
        )
        show(readyState(snapshot))
        composeRule.onNode(hasText(getString(R.string.equalizer)) and hasClickAction())
            .performScrollTo().performClick()
        waitFor(hasTestTag("sound_setting_presetEqualizerProfile"))
        composeRule.onNodeWithTag("modular_eq_preset_Acoustic").assertIsNotEnabled()
        composeRule.onNodeWithText(getString(R.string.setting_availability_requires_both_earbuds)).assertExists()
        composeRule.onNodeWithText(getString(R.string.sound_profile_eq_unavailable)).assertExists()
        assertTrue(
            "a split pair has no writable curve card",
            composeRule.onAllNodes(hasTestTag("sound_setting_volumeAdjustments"))
                .fetchSemanticsNodes().isEmpty(),
        )
    }

    @Test
    fun equalizerChipsUseLocalizedRussianPresetNamesAndKeepLargeFontSemantics() {
        val activity = composeRule.activity
        val russianContext = activity.createConfigurationContext(
            Configuration(activity.resources.configuration).apply {
                setLocale(Locale.forLanguageTag("ru"))
            },
        )
        val written = mutableListOf<List<Pair<String, Value>>>()
        composeRule.setContent {
            val base = LocalDensity.current
            CompositionLocalProvider(
                LocalConfiguration provides russianContext.resources.configuration,
                LocalResources provides russianContext.resources,
                LocalDensity provides Density(base.density, 2f),
            ) {
                OpenSCQ30Theme(dynamicColor = false) {
                    ModularDeviceSettingsScreen(
                        pilotState = readyState(
                            a3954EqualizerSnapshot(
                                localizedNames = listOf("Фирменное звучание Soundcore", "Акустика"),
                            ),
                        ),
                        pendingWrites = emptyMap(),
                        writeFeedback = null,
                        onBack = {},
                        onRetry = {},
                        onDisconnect = {},
                        setSettingValues = { values -> written += values },
                    )
                }
            }
        }

        waitFor(hasText(russianContext.getString(R.string.equalizer)) and hasClickAction())
        composeRule.onNode(hasText(russianContext.getString(R.string.equalizer)) and hasClickAction())
            .performScrollTo().performClick()
        waitFor(hasTestTag("sound_setting_volumeAdjustments"))
        composeRule.onNodeWithText("Фирменное звучание Soundcore").assertExists()
        composeRule.onNodeWithText("Акустика").assertExists()
        assertTrue(
            "the raw preset id is not the displayed chip label",
            composeRule.onAllNodesWithText("SoundcoreSignature").fetchSemanticsNodes().isEmpty(),
        )
        composeRule.onNodeWithText(russianContext.getString(R.string.sound_profile_band_count, 8))
            .assertExists()
        composeRule.onNodeWithContentDescription(
            russianContext.getString(
                R.string.sound_profile_band_accessibility,
                russianContext.getString(R.string.hz, 100),
                "0",
            ),
        ).assertExists()
        composeRule.onNodeWithContentDescription(
            russianContext.getString(R.string.sound_profile_chart_description),
        ).assertExists()
        composeRule.onNodeWithText("Акустика").performClick()
        composeRule.waitUntil(uiTimeoutMillis()) { written.isNotEmpty() }
        assertEquals(
            "the localized chip keeps sending the stable catalog option code",
            listOf("presetEqualizerProfile" to Value.StringValue("Acoustic")),
            written.single(),
        )
    }

    @Test
    fun d1301SleepAndAlarmsAreReachableFromTheStandardScreenAndSubmitCatalogWrites() {
        val written = mutableListOf<List<Pair<String, Value>>>()
        composeRule.setContent {
            OpenSCQ30Theme(dynamicColor = false) {
                ModularDeviceSettingsScreen(
                    pilotState = readyState(d1301Snapshot()),
                    pendingWrites = emptyMap(),
                    writeFeedback = null,
                    onBack = {},
                    onRetry = {},
                    onDisconnect = {},
                    setSettingValues = { written += it },
                )
            }
        }

        composeRule.onNodeWithText(getString(R.string.sound_overview_all_settings))
            .performScrollTo().performClick()
        waitFor(hasText(getString(R.string.sound_overview_sleep)) and hasClickAction())
        composeRule.onNode(hasText(getString(R.string.sound_overview_sleep)) and hasClickAction())
            .performClick()
        waitFor(hasTestTag("sound_setting_autoStopTimer"))
        composeRule.onNodeWithTag("sound_setting_autoStopTimer").assertExists()
        composeRule.onNodeWithTag("sound_setting_autoStopTimerDuration").assertExists()
        composeRule.onNodeWithTag("sound_setting_autoSwitchOnceAsleep").assertExists()
        composeRule.onNodeWithTag("sound_setting_autoStopTimerDuration").performScrollTo()
        composeRule.onNodeWithText("1").assertExists()
        composeRule.onNodeWithText("240").assertExists()
        composeRule.onNode(hasText(translateSettingId("autoStopTimer")) and isToggleable())
            .performScrollTo().assertIsEnabled().performClick()
        composeRule.waitUntil(uiTimeoutMillis()) { written.isNotEmpty() }
        assertEquals(
            listOf("autoStopTimer" to Value.BoolValue(true)),
            written.last(),
        )
        composeRule.onNodeWithContentDescription(getString(R.string.back)).performClick()

        waitFor(hasText(translateCategoryId("alarms")) and hasClickAction())
        composeRule.onNode(hasText(translateCategoryId("alarms")) and hasClickAction())
            .performClick()
        waitFor(hasTestTag("sound_setting_createAlarm"))
        composeRule.onNodeWithTag("sound_setting_createAlarm").assertExists()
        composeRule.onNodeWithTag("sound_setting_alarm1Enabled").assertExists()
        composeRule.onNodeWithTag("sound_setting_alarm1Time").assertExists()
        composeRule.onNodeWithTag("sound_setting_alarm1Repeat").assertExists()
        composeRule.onNodeWithTag("sound_setting_alarm1WakeUpTune").assertExists()
        composeRule.onNodeWithTag("sound_setting_alarm1Volume").assertExists()
        composeRule.onNodeWithTag("sound_setting_alarm1SnoozeDuration").assertExists()
        composeRule.onNodeWithTag("sound_setting_alarm2Time").assertDoesNotExist()
        composeRule.onNodeWithTag("sound_setting_noiseCancelingMode").assertDoesNotExist()
        composeRule.onNodeWithTag("sound_setting_ldac").assertDoesNotExist()
        composeRule.onNodeWithText(translateSettingId("createAlarm")).performScrollTo().performClick()
        composeRule.onNodeWithText(getString(R.string.confirm)).performClick()
        composeRule.waitUntil(uiTimeoutMillis()) {
            written.any { it == listOf("createAlarm" to Value.BoolValue(true)) }
        }
    }

    @Test
    fun modeControlsShowWaitingConfirmedAndLostStatesWithoutOptimisticValues() {
        var current by mutableStateOf(readyState(a3062Snapshot("Normal")))
        var pending by mutableStateOf<Map<String, PendingSettingWrite>>(emptyMap())
        var feedback by mutableStateOf<ModularSettingWriteFeedback?>(null)
        var retries = 0
        composeRule.setContent {
            OpenSCQ30Theme(dynamicColor = false) {
                ModularDeviceSettingsScreen(
                    pilotState = current,
                    pendingWrites = pending,
                    writeFeedback = feedback,
                    onBack = {},
                    onRetry = { retries++ },
                    onDisconnect = {},
                    setSettingValues = {},
                )
            }
        }
        composeRule.onNodeWithText(getString(R.string.sound_overview_customize)).performClick()
        waitFor(hasText(translateSettingId("windNoiseSuppression")) and isToggleable())
        val wind = composeRule.onNode(hasText(translateSettingId("windNoiseSuppression")) and isToggleable())
        wind.assertIsEnabled().assertIsOff()

        // The requested value is only a disabled pending marker (with progress); it is not stored as the
        // confirmed value yet and the pending banner is on screen.
        composeRule.runOnIdle {
            pending = mapOf("windNoiseSuppression" to PendingSettingWrite(Value.BoolValue(true), 1))
        }
        waitFor(hasText(getString(R.string.modular_write_pending)))
        wind.assertIsNotEnabled().assertIsOn()

        // A write the device did not confirm clears the pending marker and reverts the row to the old confirmed
        // value, with the typed failure visible.
        composeRule.runOnIdle {
            pending = emptyMap()
            feedback = ModularSettingWriteFeedback(
                "windNoiseSuppression",
                outcome = ModularPilotWriteOutcome.Failed(ModularPilotCommandFailure.Unconfirmed),
            )
        }
        waitFor(
            hasText(
                getString(
                    R.string.modular_write_not_confirmed,
                    getString(R.string.modular_pilot_write_unconfirmed),
                ),
            ),
        )
        composeRule.onNode(hasText(translateSettingId("windNoiseSuppression")) and isToggleable())
            .assertIsEnabled().assertIsOff()

        // A fresh confirmed snapshot is what turns the row on, and the result is the session's typed one.
        val confirmed = a3062Snapshot("Normal", windNoiseSuppression = true)
        composeRule.runOnIdle {
            pending = emptyMap()
            feedback = ModularSettingWriteFeedback(
                "windNoiseSuppression",
                outcome = ModularPilotWriteOutcome.Applied(confirmed),
            )
            current = current.copy(
                view = current.view.copy(
                    revision = current.view.revision + 1,
                    connection = ModularPilotConnection.Ready(confirmed),
                ),
            )
        }
        waitFor(hasText(getString(R.string.modular_write_applied_confirmed)))
        composeRule.onNode(hasText(translateSettingId("windNoiseSuppression")) and isToggleable())
            .assertIsEnabled().assertIsOn()

        // A link loss keeps the last confirmed row visible but read-only and offers Retry after the window.
        val reconnecting = ModularPilotState(
            sequence = current.sequence + 1,
            view = ModularPilotView(
                revision = current.view.revision + 1,
                generation = current.view.generation,
                connection = ModularPilotConnection.Reconnecting(
                    lastConfirmed = confirmed,
                    failure = disconnectedFailure(),
                ),
            ),
            sessionToken = current.sessionToken,
        )
        composeRule.runOnIdle {
            feedback = null
            current = reconnecting
        }
        waitFor(hasText(getString(R.string.sound_overview_reconnecting)))
        composeRule.onNodeWithTag("modular_reconnecting_cause")
            .assertTextEquals(getString(R.string.modular_pilot_failure_disconnected))
        composeRule.onNodeWithTag("modular_reconnecting_reconnect").assertExists()
        composeRule.onNode(hasText(translateSettingId("windNoiseSuppression")) and isToggleable())
            .assertIsNotEnabled().assertIsOn()

        val failed = ModularPilotState(
            sequence = reconnecting.sequence + 1,
            view = ModularPilotView(
                revision = reconnecting.view.revision + 1,
                generation = reconnecting.view.generation,
                connection = ModularPilotConnection.Failed(
                    failure = disconnectedFailure(),
                    lastConfirmed = confirmed,
                ),
            ),
            sessionToken = current.sessionToken,
        )
        composeRule.runOnIdle { current = failed }
        waitFor(hasText(getString(R.string.modular_pilot_reconnect)))
        composeRule.onNodeWithText(getString(R.string.modular_pilot_reconnect)).performClick()
        assertEquals(1, retries)
        composeRule.onNode(hasText(translateSettingId("windNoiseSuppression")) and isToggleable())
            .assertIsNotEnabled().assertIsOn()

        // A fresh Ready revision makes the controls writable again; the accepted snapshot is not reused.
        val fresh = ModularPilotState(
            sequence = failed.sequence + 1,
            view = ModularPilotView(
                revision = failed.view.revision + 1,
                generation = failed.view.generation + 1,
                connection = ModularPilotConnection.Ready(confirmed),
            ),
            sessionToken = ModularSessionToken(4),
        )
        composeRule.runOnIdle { current = fresh }
        composeRule.onNode(hasText(translateSettingId("windNoiseSuppression")) and isToggleable())
            .assertIsEnabled().assertIsOn()
    }

    @Test
    fun anAcceptedAcknowledgementDoesNotTurnTheModeTileIntoTheRequestedValue() {
        val confirmed = a3062Snapshot("Normal")
        val requested = a3062Snapshot("NoiseCanceling")
        show(
            readyState(confirmed),
            feedback = ModularSettingWriteFeedback(
                "ambientSoundMode",
                outcome = ModularPilotWriteOutcome.Accepted(requested),
            ),
        )

        waitFor(hasText(getString(R.string.modular_write_accepted_unconfirmed)))
        composeRule.onNode(hasText("Normal") and isSelectable()).assertIsSelected()
        composeRule.onNode(hasText("Noise canceling") and isSelectable()).assertIsNotSelected()
    }

    @Test
    fun aPermissionDenialFromTheServiceShowsItsTypedCauseAndRetry() {
        var retries = 0
        val denied = ModularPilotState(
            sequence = 2,
            view = ModularPilotView(
                revision = 1,
                generation = 1,
                connection = ModularPilotConnection.Failed(
                    failure = ModularPilotFailure.Transport(
                        stage = ModularPilotIoStage.CONNECT,
                        failure = ModularPilotTransportFailure.ACCESS_DENIED,
                    ),
                    lastConfirmed = null,
                ),
            ),
            sessionToken = null,
        )
        composeRule.setContent {
            OpenSCQ30Theme(dynamicColor = false) {
                ModularDeviceSettingsScreen(
                    pilotState = denied,
                    pendingWrites = emptyMap(),
                    writeFeedback = null,
                    onBack = {},
                    onRetry = { retries++ },
                    onDisconnect = {},
                    setSettingValues = {},
                )
            }
        }

        composeRule.onNodeWithText(getString(R.string.modular_pilot_failure_access_denied)).assertExists()
        composeRule.onNodeWithText(getString(R.string.sound_overview_retry)).performClick()
        assertEquals(1, retries)
    }

    @Test
    fun lightDarkLargeFontAndSemanticsKeepTheScreenUsable() {
        var dark by mutableStateOf(false)
        var largeText by mutableStateOf(false)
        composeRule.setContent {
            val base = LocalDensity.current
            OpenSCQ30Theme(darkTheme = dark, dynamicColor = false) {
                CompositionLocalProvider(
                    LocalDensity provides Density(base.density, if (largeText) 2f else base.fontScale),
                ) {
                    ModularDeviceSettingsScreen(
                        pilotState = readyState(a3062Snapshot("Normal")),
                        pendingWrites = emptyMap(),
                        writeFeedback = null,
                        onBack = {},
                        onRetry = {},
                        onDisconnect = {},
                        setSettingValues = {},
                    )
                }
            }
        }

        // Both colour schemes keep the same content and controls.
        waitFor(hasText(getString(R.string.sound_overview_customize)))
        composeRule.onNodeWithContentDescription(getString(R.string.sound_overview_device_actions)).assertExists()
        composeRule.onNodeWithContentDescription(getString(R.string.sound_overview_devices)).assertExists()
        composeRule.runOnIdle { dark = true }
        composeRule.waitForIdle()
        composeRule.onNodeWithText(getString(R.string.sound_overview_firmware, "01.20")).assertExists()
        composeRule.onNodeWithText(getString(R.string.sound_overview_customize)).assertExists()

        // The system 2x font scale still reaches the mode page and its accessible radio controls.
        composeRule.runOnIdle { largeText = true }
        composeRule.waitForIdle()
        composeRule.onNodeWithText(getString(R.string.sound_overview_customize)).performScrollTo().performClick()
        waitFor(hasText(getString(R.string.sound_device_modes_headline)))
        waitFor(hasText("Normal") and isSelectable())
        composeRule.onNode(hasText("Normal") and isSelectable()).assertIsSelected()
        composeRule.onNodeWithContentDescription(getString(R.string.back)).assertExists()
        composeRule.runOnIdle {
            dark = false
            largeText = false
        }
        composeRule.waitForIdle()
        composeRule.onNode(hasText("Normal") and isSelectable()).assertIsSelected()
    }

    @Test
    fun russianResourcesLocalizeTheStandardScreenChromeAndActions() {
        val activity = composeRule.activity
        val russianContext = activity.createConfigurationContext(
            Configuration(activity.resources.configuration).apply {
                setLocale(Locale.forLanguageTag("ru"))
            },
        )
        composeRule.setContent {
            CompositionLocalProvider(
                LocalConfiguration provides russianContext.resources.configuration,
                LocalResources provides russianContext.resources,
            ) {
                OpenSCQ30Theme(dynamicColor = false) {
                    ModularDeviceSettingsScreen(
                        pilotState = readyState(a3062Snapshot("Normal")),
                        pendingWrites = emptyMap(),
                        writeFeedback = null,
                        onBack = {},
                        onRetry = {},
                        onDisconnect = {},
                        setSettingValues = {},
                    )
                }
            }
        }

        waitFor(hasText(russianContext.getString(R.string.sound_overview_firmware, "01.20")))
        composeRule.onNodeWithContentDescription(russianContext.getString(R.string.sound_overview_devices))
            .assertExists()
        composeRule.onNodeWithText(russianContext.getString(R.string.sound_overview_customize)).performClick()
        waitFor(hasText(russianContext.getString(R.string.sound_device_modes_headline)))
        composeRule.onNodeWithContentDescription(russianContext.getString(R.string.back)).assertExists()
    }

    @Test
    fun a3949OneEarbudControlsUseThePresentHostSideAndConfirmResetExplicitly() {
        val base = a3949Snapshot()
        val oneEarbud = base.copy(
            catalog = base.catalog.map { entry ->
                when (entry.settingId) {
                    "twsStatus" -> entry.copy(
                        setting = Setting.InformationSetting("Disconnected", "Disconnected"),
                    )

                    "hostDevice" -> entry.copy(
                        setting = Setting.InformationSetting("Right", "Right"),
                    )

                    else -> entry
                }
            }.filterNot { it.settingId.startsWith("left") },
        )
        var current by mutableStateOf(readyState(oneEarbud))
        val written = mutableListOf<List<Pair<String, Value>>>()
        composeRule.setContent {
            OpenSCQ30Theme(dynamicColor = false) {
                ModularDeviceSettingsScreen(
                    pilotState = current,
                    pendingWrites = emptyMap(),
                    writeFeedback = null,
                    onBack = {},
                    onRetry = {},
                    onDisconnect = {},
                    setSettingValues = { values ->
                        written += values
                        current = current.copy(
                            view = current.view.copy(
                                revision = current.view.revision + 1,
                                connection = ModularPilotConnection.Ready(
                                    applyValues(requireReadySnapshot(current), values),
                                ),
                            ),
                        )
                    },
                )
            }
        }

        composeRule.onNode(hasText(getString(R.string.sound_overview_controls)) and hasClickAction())
            .performScrollTo().performClick()
        waitFor(hasTestTag("sound_setting_rightSinglePress"))
        composeRule.onNodeWithTag("sound_setting_leftSinglePress").assertDoesNotExist()
        assertTrue(
            "the present host side is the only side offered for a one-earbud A3949",
            composeRule.onAllNodesWithText(getString(R.string.sound_device_left_earbud))
                .fetchSemanticsNodes().isEmpty(),
        )
        composeRule.onNode(
            hasText(getString(R.string.sound_device_right_earbud)) and hasClickAction(),
        ).assertExists()

        composeRule.onNodeWithTag("sound_setting_rightSinglePress").performScrollTo().performClick()
        waitFor(hasText("Previous song") and isSelectable())
        composeRule.onNode(hasText("Previous song") and isSelectable()).performClick()
        composeRule.waitUntil(uiTimeoutMillis()) { written.isNotEmpty() }
        assertEquals(
            listOf(listOf("rightSinglePress" to Value.OptionalStringValue("PreviousSong"))),
            written.toList(),
        )
        waitFor(hasText("Previous song"))

        val beforeReset = written.size
        val resetLabel = translateSettingId("resetButtonsToDefault")
        composeRule.onNode(hasText(resetLabel) and hasClickAction()).performScrollTo().performClick()
        waitFor(hasText(getString(R.string.confirm)) and hasClickAction())
        assertEquals("reset needs explicit confirmation before any action is sent", beforeReset, written.size)
        composeRule.onNode(hasText(getString(R.string.confirm)) and hasClickAction()).performClick()
        composeRule.waitUntil(uiTimeoutMillis()) { written.size == beforeReset + 1 }
        assertEquals(
            listOf("resetButtonsToDefault" to Value.BoolValue(true)),
            written.last(),
        )
    }

    @Test
    fun a3949OneEarbudWithoutAConfirmedHostOffersNoGestureRowsButKeepsReset() {
        val base = a3949Snapshot()
        val gestureIds = setOf(
            "leftSinglePress",
            "rightSinglePress",
            "leftDoublePress",
            "rightDoublePress",
            "leftLongPress",
            "rightLongPress",
        )
        val unknownHost = base.copy(
            catalog = base.catalog.map { entry ->
                if (entry.settingId == "twsStatus") {
                    entry.copy(setting = Setting.InformationSetting("Disconnected", "Disconnected"))
                } else {
                    entry
                }
            }.filterNot { it.settingId == "hostDevice" || it.settingId in gestureIds },
        )
        show(readyState(unknownHost))

        composeRule.onNode(hasText(getString(R.string.sound_overview_controls)) and hasClickAction())
            .performScrollTo().performClick()
        waitFor(hasText(translateSettingId("resetButtonsToDefault")) and hasClickAction())
        for (id in listOf(
            "leftSinglePress",
            "rightSinglePress",
            "leftDoublePress",
            "rightDoublePress",
            "leftLongPress",
            "rightLongPress",
        )) {
            composeRule.onNodeWithTag("sound_setting_$id").assertDoesNotExist()
        }
        assertTrue(
            "an unconfirmed host offers neither earbud side as active",
            composeRule.onAllNodesWithText(getString(R.string.sound_device_left_earbud))
                .fetchSemanticsNodes().isEmpty() &&
                composeRule.onAllNodesWithText(getString(R.string.sound_device_right_earbud))
                    .fetchSemanticsNodes().isEmpty(),
        )
    }

    @Test
    fun a3931EnabledGestureRowsAreEditableInCompose() {
        val allGestures = linkedMapOf(
            "leftDoublePress" to "VolumeDown",
            "leftLongPress" to "PreviousSong",
            "rightDoublePress" to "NextSong",
            "rightLongPress" to "AmbientSoundMode",
            "leftSinglePress" to "VoiceAssistant",
            "rightSinglePress" to "PreviousSong",
        )
        val written = mutableListOf<List<Pair<String, Value>>>()
        composeRule.setContent {
            OpenSCQ30Theme(dynamicColor = false) {
                ModularDeviceSettingsScreen(
                    pilotState = readyState(a3931FamilySnapshot("A3931", allGestures)),
                    pendingWrites = emptyMap(),
                    writeFeedback = null,
                    onBack = {},
                    onRetry = {},
                    onDisconnect = {},
                    setSettingValues = { values -> written += values },
                )
            }
        }
        composeRule.onNode(hasText(getString(R.string.sound_overview_controls)) and hasClickAction())
            .performScrollTo().performClick()
        waitFor(hasTestTag("sound_setting_leftDoublePress"))
        for (id in listOf("leftDoublePress", "leftLongPress", "leftSinglePress")) {
            composeRule.onNodeWithTag("sound_setting_$id").assertExists()
        }
        for (id in listOf("rightDoublePress", "rightLongPress", "rightSinglePress")) {
            composeRule.onNodeWithTag("sound_setting_$id").assertDoesNotExist()
        }
        // The controls page shows one earbud side at a time; the right chip
        // exposes the three right-side gestures without inventing hidden rows.
        composeRule.onNode(
            hasText(getString(R.string.sound_device_right_earbud)) and hasClickAction(),
        ).performClick()
        waitFor(hasTestTag("sound_setting_rightLongPress"))
        for (id in listOf("rightDoublePress", "rightLongPress", "rightSinglePress")) {
            composeRule.onNodeWithTag("sound_setting_$id").assertExists()
        }
        for (id in listOf("leftDoublePress", "leftLongPress", "leftSinglePress")) {
            composeRule.onNodeWithTag("sound_setting_$id").assertDoesNotExist()
        }
        composeRule.onNodeWithTag("sound_setting_rightLongPress").performScrollTo().performClick()
        waitFor(hasText("Play/pause") and isSelectable())
        composeRule.onNode(hasText("Play/pause") and isSelectable()).performClick()
        composeRule.waitUntil(uiTimeoutMillis()) { written.isNotEmpty() }
        assertEquals(
            listOf(listOf("rightLongPress" to Value.OptionalStringValue("PlayPause"))),
            written.toList(),
        )
    }

    @Test
    fun a3935MixedGestureRowsShowOnlyEnabledRowsInCompose() {
        val mixedGestures = linkedMapOf(
            "leftDoublePress" to "VolumeDown",
            "rightDoublePress" to "NextSong",
            "leftSinglePress" to "VoiceAssistant",
        )
        show(readyState(a3931FamilySnapshot("A3935", mixedGestures)))
        composeRule.onNode(hasText(getString(R.string.sound_overview_controls)) and hasClickAction())
            .performScrollTo().performClick()
        waitFor(hasTestTag("sound_setting_leftDoublePress"))
        for (id in listOf("leftDoublePress", "leftSinglePress")) {
            composeRule.onNodeWithTag("sound_setting_$id").assertExists()
        }
        for (id in listOf("leftLongPress", "rightDoublePress", "rightLongPress", "rightSinglePress")) {
            composeRule.onNodeWithTag("sound_setting_$id").assertDoesNotExist()
        }
        composeRule.onNode(
            hasText(getString(R.string.sound_device_right_earbud)) and hasClickAction(),
        ).performClick()
        waitFor(hasTestTag("sound_setting_rightDoublePress"))
        composeRule.onNodeWithTag("sound_setting_rightDoublePress").assertExists()
        for (id in listOf(
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "rightLongPress",
            "rightSinglePress",
        )) {
            composeRule.onNodeWithTag("sound_setting_$id").assertDoesNotExist()
        }
    }

    @Test
    fun a3935DisabledGestureRowsAreAbsentFromCompose() {
        show(readyState(a3931FamilySnapshot("A3935", emptyMap())))
        composeRule.onNode(hasText(getString(R.string.sound_overview_controls)) and hasClickAction())
            .performScrollTo().performClick()
        waitFor(hasTestTag("sound_setting_touchTone"))
        for (id in listOf(
            "leftDoublePress",
            "leftLongPress",
            "rightDoublePress",
            "rightLongPress",
            "leftSinglePress",
            "rightSinglePress",
        )) {
            composeRule.onNodeWithTag("sound_setting_$id").assertDoesNotExist()
        }
    }

    @Test
    fun a3028AutoPowerOffRowFollowsConfirmedCatalogAvailabilityInCompose() {
        assertAutoPowerOffComposeAvailability("A3028")
    }

    @Test
    fun a3029AutoPowerOffRowFollowsConfirmedCatalogAvailabilityInCompose() {
        assertAutoPowerOffComposeAvailability("A3029")
    }

    private fun assertAutoPowerOffComposeAvailability(code: String) {
        var current by mutableStateOf(readyState(a3028FamilySnapshot(code, includeAutoPowerOff = true)))
        composeRule.setContent {
            OpenSCQ30Theme(dynamicColor = false) {
                ModularDeviceSettingsScreen(
                    pilotState = current,
                    pendingWrites = emptyMap(),
                    writeFeedback = null,
                    onBack = {},
                    onRetry = {},
                    onDisconnect = {},
                    setSettingValues = {},
                )
            }
        }

        val allSettings = getString(R.string.sound_overview_all_settings)
        val power = getString(R.string.sound_overview_power)
        waitFor(hasText(allSettings) and hasClickAction())
        composeRule.onNode(hasText(allSettings) and hasClickAction()).performScrollTo().performClick()
        waitFor(hasText(power) and hasClickAction())
        composeRule.onNode(hasText(power) and hasClickAction()).performScrollTo().performClick()
        waitFor(hasTestTag("sound_setting_autoPowerOff"))
        composeRule.onNodeWithTag("sound_setting_autoPowerOff").assertExists()
        composeRule.onNodeWithText("60 minutes").assertExists()

        // The 60-byte confirmed state omits autoPowerOff: the row and its Power shortcut disappear.
        composeRule.runOnIdle {
            current = readyState(a3028FamilySnapshot(code, includeAutoPowerOff = false))
        }
        composeRule.waitUntil(uiTimeoutMillis()) {
            composeRule.onAllNodes(hasTestTag("sound_setting_autoPowerOff")).fetchSemanticsNodes().isEmpty()
        }
        composeRule.onNodeWithTag("sound_setting_autoPowerOff").assertDoesNotExist()
        composeRule.onNodeWithContentDescription(getString(R.string.back)).performClick()
        composeRule.waitUntil(uiTimeoutMillis()) {
            composeRule.onAllNodes(hasText(power) and hasClickAction()).fetchSemanticsNodes().isEmpty()
        }
        composeRule.onNode(hasText(power) and hasClickAction()).assertDoesNotExist()
    }

    @Test
    fun a3951SubmodeRowsAndOptionsFollowTheAmbientModeInCompose() {
        var current by mutableStateOf(readyState(a3951SubmodeSnapshot("NoiseCanceling")))
        val written = mutableListOf<List<Pair<String, Value>>>()
        composeRule.setContent {
            OpenSCQ30Theme(dynamicColor = false) {
                ModularDeviceSettingsScreen(
                    pilotState = current,
                    pendingWrites = emptyMap(),
                    writeFeedback = null,
                    onBack = {},
                    onRetry = {},
                    onDisconnect = {},
                    setSettingValues = { values ->
                        written += values
                        current = current.copy(
                            view = current.view.copy(
                                revision = current.view.revision + 1,
                                connection = ModularPilotConnection.Ready(
                                    applyValues(requireReadySnapshot(current), values),
                                ),
                            ),
                        )
                    },
                )
            }
        }

        composeRule.onNodeWithText(getString(R.string.sound_overview_customize)).performClick()
        waitFor(hasTestTag("sound_setting_noiseCancelingMode"))
        composeRule.onNodeWithTag("sound_setting_noiseCancelingMode").assertExists()
        composeRule.onNodeWithTag("sound_setting_customNoiseCanceling").assertExists()
        composeRule.onNodeWithTag("sound_setting_transparencyMode").assertDoesNotExist()

        composeRule.onNodeWithTag("sound_setting_noiseCancelingMode").performScrollTo().performClick()
        waitFor(hasText("Custom") and isSelectable())
        for (label in listOf("Transport", "Indoor", "Outdoor", "Custom")) {
            composeRule.onNode(hasText(label) and isSelectable()).assertExists()
        }
        composeRule.onNode(hasText("Outdoor") and isSelectable()).performClick()
        composeRule.waitUntil(uiTimeoutMillis()) { written.isNotEmpty() }
        assertEquals(
            listOf(listOf("noiseCancelingMode" to Value.StringValue("Outdoor"))),
            written,
        )
        composeRule.waitUntil(uiTimeoutMillis()) { subModeValue(current) == "Outdoor" }

        composeRule.runOnIdle {
            current = current.copy(
                view = current.view.copy(
                    revision = current.view.revision + 1,
                    connection = ModularPilotConnection.Ready(a3951SubmodeSnapshot("Transparency")),
                ),
            )
        }
        waitFor(hasTestTag("sound_setting_transparencyMode"))
        composeRule.onNodeWithTag("sound_setting_transparencyMode").assertExists()
        composeRule.onNodeWithTag("sound_setting_noiseCancelingMode").assertDoesNotExist()
        composeRule.onNodeWithTag("sound_setting_customNoiseCanceling").assertDoesNotExist()

        composeRule.onNodeWithTag("sound_setting_transparencyMode").performScrollTo().performClick()
        waitFor(hasText("Vocal Mode") and isSelectable())
        composeRule.onNode(hasText("Vocal Mode") and isSelectable()).assertIsSelected()
        composeRule.onNode(hasText("Fully Transparent") and isSelectable()).assertExists()
        composeRule.onNode(hasText("Fully Transparent") and isSelectable()).performClick()
        composeRule.waitUntil(uiTimeoutMillis()) { written.size == 2 }
        assertEquals(
            listOf("transparencyMode" to Value.StringValue("FullyTransparent")),
            written.last(),
        )

        // Normal keeps every sub-mode row hidden: the shared mode rule owns the visibility.
        composeRule.runOnIdle {
            current = current.copy(
                view = current.view.copy(
                    revision = current.view.revision + 1,
                    connection = ModularPilotConnection.Ready(a3951SubmodeSnapshot("Normal")),
                ),
            )
        }
        composeRule.waitUntil(uiTimeoutMillis()) {
            listOf("noiseCancelingMode", "customNoiseCanceling", "transparencyMode").all { id ->
                composeRule.onAllNodes(hasTestTag("sound_setting_$id")).fetchSemanticsNodes().isEmpty()
            }
        }
        composeRule.onNodeWithText(getString(R.string.sound_device_modes_headline)).assertExists()
        for (id in listOf("noiseCancelingMode", "customNoiseCanceling", "transparencyMode")) {
            composeRule.onNodeWithTag("sound_setting_$id").assertDoesNotExist()
        }
    }

    private fun a3028FamilySnapshot(model: String, includeAutoPowerOff: Boolean): ModularPilotSnapshot = snapshot(
        model = model,
        firmware = "04.33",
        battery = ModularPilotBattery(device = null, left = 90, right = 90, case = null),
        catalog = buildList {
            add(info("batteryLevel", "deviceInformation", "90%"))
            add(
                select(
                    "ambientSoundMode",
                    "soundModes",
                    listOf("Normal", "Transparency", "NoiseCanceling"),
                    listOf("Normal", "Transparency", "Noise canceling"),
                    "Normal",
                ),
            )
            if (includeAutoPowerOff) {
                add(
                    select(
                        "autoPowerOff",
                        "miscellaneous",
                        listOf("disabled", "30m", "60m", "90m", "120m"),
                        listOf("Disabled", "30 minutes", "60 minutes", "90 minutes", "120 minutes"),
                        "60m",
                    ),
                )
            }
        },
    )

    private fun a3951SubmodeSnapshot(ambientSoundMode: String): ModularPilotSnapshot = snapshot(
        model = "A3951",
        firmware = "01.80",
        battery = ModularPilotBattery(device = null, left = 100, right = 40, case = null),
        catalog = listOf(
            select(
                "ambientSoundMode",
                "soundModes",
                listOf("Normal", "Transparency", "NoiseCanceling"),
                listOf("Normal", "Transparency", "Noise canceling"),
                ambientSoundMode,
            ),
            select(
                "noiseCancelingMode",
                "soundModes",
                listOf("Transport", "Indoor", "Outdoor", "Custom"),
                listOf("Transport", "Indoor", "Outdoor", "Custom"),
                "Custom",
            ),
            range("customNoiseCanceling", "soundModes", 0, 10, 1, 10),
            select(
                "transparencyMode",
                "soundModes",
                listOf("FullyTransparent", "VocalMode"),
                listOf("Fully Transparent", "Vocal Mode"),
                "VocalMode",
            ),
            toggle("touchTone", "miscellaneous", false),
        ),
    )

    private fun a3931FamilySnapshot(model: String, gestures: Map<String, String>): ModularPilotSnapshot {
        val options = listOf(
            "VolumeUp",
            "VolumeDown",
            "PreviousSong",
            "NextSong",
            "AmbientSoundMode",
            "VoiceAssistant",
            "PlayPause",
        )
        val labels = listOf(
            "Volume up",
            "Volume down",
            "Previous song",
            "Next song",
            "Ambient sound mode",
            "Voice assistant",
            "Play/pause",
        )
        return snapshot(
            model = model,
            firmware = "00.00",
            battery = ModularPilotBattery(device = null, left = 80, right = 80, case = null),
            catalog = listOf(
                info("twsStatus", "deviceInformation", "Connected"),
                toggle("autoPowerOff", "miscellaneous", false),
                toggle("touchTone", "miscellaneous", false),
            ) + gestures.map { (id, value) ->
                ModularPilotCatalogEntry(
                    settingId = id,
                    category = "buttonConfiguration",
                    kind = ModularPilotSettingKind.CONTROL,
                    setting = Setting.OptionalSelectSetting(Select(options, labels), value),
                    availability = ModularPilotAvailability.Available,
                )
            },
        )
    }

    @Test
    fun russianControlsPageKeepsItsLocalizedChromeSideLabelsAndGestureOptions() {
        val activity = composeRule.activity
        val russianContext = activity.createConfigurationContext(
            Configuration(activity.resources.configuration).apply {
                setLocale(Locale.forLanguageTag("ru"))
            },
        )
        composeRule.setContent {
            CompositionLocalProvider(
                LocalConfiguration provides russianContext.resources.configuration,
                LocalResources provides russianContext.resources,
            ) {
                OpenSCQ30Theme(dynamicColor = false) {
                    ModularDeviceSettingsScreen(
                        pilotState = readyState(
                            a3949Snapshot(
                                gestureLabels = listOf("Воспроизведение / пауза", "Предыдущий трек"),
                            ),
                        ),
                        pendingWrites = emptyMap(),
                        writeFeedback = null,
                        onBack = {},
                        onRetry = {},
                        onDisconnect = {},
                        setSettingValues = {},
                    )
                }
            }
        }

        composeRule.onNode(
            hasText(russianContext.getString(R.string.sound_overview_controls)) and hasClickAction(),
        ).performScrollTo().performClick()
        waitFor(hasText(russianContext.getString(R.string.sound_device_controls_headline)))
        composeRule.onNode(
            hasText(russianContext.getString(R.string.sound_device_left_earbud)) and hasClickAction(),
        ).assertExists()
        composeRule.onNode(
            hasText(russianContext.getString(R.string.sound_device_right_earbud)) and hasClickAction(),
        ).assertExists()
        composeRule.onNodeWithContentDescription(russianContext.getString(R.string.back)).assertExists()

        // With both earbuds connected the page opens on the left side; select
        // the right chip before opening its gesture sheet.
        composeRule.onNode(
            hasText(russianContext.getString(R.string.sound_device_right_earbud)) and hasClickAction(),
        ).performClick()
        waitFor(hasTestTag("sound_setting_rightSinglePress"))
        composeRule.onNodeWithTag("sound_setting_rightSinglePress").performScrollTo().performClick()
        waitFor(hasText("Предыдущий трек") and isSelectable())
        composeRule.onNode(hasText("Предыдущий трек") and isSelectable()).assertExists()
        assertTrue(
            "the gesture sheet uses localized option labels instead of the English catalog fallback",
            composeRule.onAllNodesWithText("Previous song").fetchSemanticsNodes().isEmpty(),
        )
    }

    @Test
    fun notificationSlotConfigurationIsReachableFromTheStandardClosedModeScreen() {
        composeRule.setContent {
            OpenSCQ30Theme(dynamicColor = false) {
                ModularDeviceSettingsScreen(
                    pilotState = readyState(a3954Snapshot()),
                    pendingWrites = emptyMap(),
                    writeFeedback = null,
                    onBack = {},
                    onRetry = {},
                    onDisconnect = {},
                    setSettingValues = {},
                    featuredSettingSlots = listOf("batteryLevelLeft", null),
                    quickPresetSlots = listOf("Travel", null),
                )
            }
        }

        composeRule.onAllNodesWithText(getString(R.string.settings)).onFirst().performClick()
        waitFor(hasText(getString(R.string.sound_experimental)))
        composeRule.onNode(hasScrollAction()).performScrollToNode(
            hasText(getString(R.string.sound_notification_controls)),
        )
        waitFor(hasText(getString(R.string.sound_notification_controls)))
        composeRule.onNodeWithText(getString(R.string.sound_notification_controls)).performClick()
        waitFor(hasText(getString(R.string.featured_setting_x, 1)))
        composeRule.onNodeWithText(getString(R.string.featured_setting_x, 1)).assertExists()
        composeRule.onNodeWithText(getString(R.string.featured_setting_x, 2)).assertExists()
        composeRule.onNodeWithText(getString(R.string.quick_preset_slot_x, 1)).assertExists()
        composeRule.onNodeWithText(getString(R.string.quick_preset_slot_x, 2)).assertExists()
    }

    @Test
    fun a3909BatteryTilesShowBothReportedSidesInCompose() {
        val leftLabel = getString(R.string.sound_overview_left)
        val rightLabel = getString(R.string.sound_overview_right)
        show(
            readyState(
                a3909BatterySnapshot(
                    model = "A3909",
                    twsConnected = true,
                    left = 1,
                    right = 4,
                ),
            ),
        )
        waitFor(hasContentDescription("$leftLabel: 20%"))
        composeRule.onNodeWithContentDescription("$leftLabel: 20%").assertExists()
        composeRule.onNodeWithContentDescription("$rightLabel: 80%").assertExists()
        composeRule.onNodeWithContentDescription("$leftLabel: 0%").assertDoesNotExist()
        composeRule.onNodeWithContentDescription("$rightLabel: 0%").assertDoesNotExist()
    }

    @Test
    fun a3909AbsentLeftKeepsTheSharedMissingMarkerOrNoTileInCompose() {
        val leftLabel = getString(R.string.sound_overview_left)
        val rightLabel = getString(R.string.sound_overview_right)
        // Captured state: TWS disconnected and left marker 0xFF. The shared overview replaces the
        // missing earbud tile with a dash; it never renders 0% or copies the right level.
        show(
            readyState(
                a3909BatterySnapshot(
                    model = "A3909",
                    twsConnected = false,
                    left = 0xFF,
                    right = 5,
                ),
            ),
        )
        waitFor(hasContentDescription("$rightLabel: 100%"))
        composeRule.onNodeWithContentDescription("$leftLabel: —").assertExists()
        composeRule.onNodeWithContentDescription("$rightLabel: 100%").assertExists()
        composeRule.onNodeWithContentDescription("$leftLabel: 0%").assertDoesNotExist()
        composeRule.onNodeWithContentDescription("$leftLabel: 100%").assertDoesNotExist()
    }

    @Test
    fun a3909AbsentLeftWithConnectedFlagShowsOnlyTheReportedRightTileInCompose() {
        val leftLabel = getString(R.string.sound_overview_left)
        val rightLabel = getString(R.string.sound_overview_right)
        // Reconstructed variant: TWS flag connected, left marker 0xFF, right raw step 2 (40%).
        // The TWS flag alone does not prove a left level, so no left tile is synthesized.
        show(
            readyState(
                a3909BatterySnapshot(
                    model = "A3909",
                    twsConnected = true,
                    left = 0xFF,
                    right = 2,
                ),
            ),
        )
        waitFor(hasContentDescription("$rightLabel: 40%"))
        composeRule.onNodeWithContentDescription("$rightLabel: 40%").assertExists()
        assertTrue(
            "the absent left row is not replaced by a dash or a copied value while TWS is connected",
            composeRule.onAllNodes(hasContentDescription("$leftLabel:", substring = true))
                .fetchSemanticsNodes().isEmpty(),
        )
        composeRule.onNodeWithContentDescription("$leftLabel: 0%").assertDoesNotExist()
        composeRule.onNodeWithContentDescription("$leftLabel: 40%").assertDoesNotExist()
    }

    private fun a3909BatterySnapshot(
        model: String,
        twsConnected: Boolean,
        left: Int,
        right: Int,
    ): ModularPilotSnapshot {
        val information = buildList {
            add(info("twsStatus", "deviceInformation", if (twsConnected) "Connected" else "Disconnected"))
            if (left != 0xFF) add(info("batteryLevelLeft", "deviceInformation", legacyBatteryText(left)))
            if (right != 0xFF) add(info("batteryLevelRight", "deviceInformation", legacyBatteryText(right)))
        }
        return snapshot(
            model = model,
            firmware = "01.28",
            battery = ModularPilotBattery(
                device = null,
                left = if (left == 0xFF) null else legacyBatteryNumber(left),
                right = if (right == 0xFF) null else legacyBatteryNumber(right),
                case = null,
            ),
            catalog = information,
        )
    }

    private fun legacyBatteryText(raw: Int): String = when (raw) {
        0 -> "0%"
        1 -> "20%"
        2 -> "40%"
        3 -> "60%"
        4 -> "80%"
        5 -> "100%"
        else -> error("raw battery step $raw is not on the legacy dual_battery(5) table")
    }

    private fun legacyBatteryNumber(raw: Int): Int = when (raw) {
        0 -> 0
        1 -> 20
        2 -> 40
        3 -> 60
        4 -> 80
        5 -> 100
        else -> error("raw battery step $raw is not on the legacy dual_battery(5) table")
    }

    @Test
    fun a3955ImmersiveActionOffersExplicitChoicesWithoutAFakeCurrentModeAndKeepsAcceptedSeparate() {
        val snapshot = snapshot(
            model = "A3955",
            firmware = "01.61",
            battery = ModularPilotBattery(device = null, left = 100, right = 100, case = 60),
            catalog = listOf(
                ModularPilotCatalogEntry(
                    settingId = "immersiveExperience",
                    category = "miscellaneous",
                    kind = ModularPilotSettingKind.ACTION,
                    setting = Setting.ActionSelectSetting(
                        Select(
                            listOf("Disabled", "GamingMode", "MovieMode"),
                            listOf("Disabled", "Gaming mode", "Movie mode"),
                        ),
                    ),
                    availability = ModularPilotAvailability.Available,
                ),
            ),
        )
        val written = mutableListOf<List<Pair<String, Value>>>()
        var feedback by mutableStateOf<ModularSettingWriteFeedback?>(null)
        composeRule.setContent {
            OpenSCQ30Theme(dynamicColor = false) {
                ModularDeviceSettingsScreen(
                    pilotState = readyState(snapshot),
                    pendingWrites = emptyMap(),
                    writeFeedback = feedback,
                    onBack = {},
                    onRetry = {},
                    onDisconnect = {},
                    setSettingValues = { values ->
                        written += values
                        feedback = ModularSettingWriteFeedback(
                            "immersiveExperience",
                            outcome = ModularPilotWriteOutcome.Accepted(snapshot),
                        )
                    },
                )
            }
        }

        composeRule.onNodeWithText(getString(R.string.sound_overview_all_settings))
            .performScrollTo().performClick()
        waitFor(hasText(getString(R.string.sound_overview_effects)) and hasClickAction())
        composeRule.onNode(hasText(getString(R.string.sound_overview_effects)) and hasClickAction())
            .performClick()
        waitFor(hasTestTag("sound_setting_immersiveExperience"))
        val unknown = getString(R.string.modular_action_current_unknown)
        composeRule.onNodeWithTag("sound_setting_immersiveExperience").assertExists()
        composeRule.onNodeWithText(unknown).assertExists()
        for (label in listOf("Disabled", "Gaming mode", "Movie mode")) {
            assertTrue(
                "no mode is marked as the current mode before an explicit choice: $label",
                composeRule.onAllNodes(hasText(label) and isSelected()).fetchSemanticsNodes().isEmpty(),
            )
        }

        composeRule.onNodeWithText(translateSettingId("immersiveExperience")).performClick()
        waitFor(hasTestTag("sound_action_option_GamingMode"))
        composeRule.onNodeWithTag("sound_action_option_GamingMode").performClick()
        composeRule.waitUntil(uiTimeoutMillis()) { written.isNotEmpty() }
        assertEquals(
            listOf(listOf("immersiveExperience" to Value.StringValue("GamingMode"))),
            written,
        )

        // The accepted action is displayed separately as an acknowledgement-only result;
        // the row still shows that the actual mode is unknown.
        waitFor(hasText(getString(R.string.modular_write_accepted_unconfirmed)))
        composeRule.onNodeWithText(getString(R.string.modular_write_accepted_unconfirmed)).assertExists()
        composeRule.onNodeWithText(unknown).assertExists()
        for (label in listOf("Disabled", "Gaming mode", "Movie mode")) {
            assertTrue(
                "the accepted action is never rendered as the selected current mode: $label",
                composeRule.onAllNodes(hasText(label) and isSelected()).fetchSemanticsNodes().isEmpty(),
            )
        }
    }

    @Test
    fun aBlockedPhoneLinkRendersTheBlockedBannerAndStaleValuesNotice() {
        composeRule.setContent {
            OpenSCQ30Theme(dynamicColor = false) {
                ModularDeviceSettingsScreen(
                    pilotState = readyState(a3954Snapshot()),
                    phoneLinkBlocked = true,
                    phoneLinkSyncing = false,
                    pendingWrites = emptyMap(),
                    writeFeedback = null,
                    onBack = {},
                    onRetry = {},
                    onDisconnect = {},
                    setSettingValues = {},
                )
            }
        }

        waitFor(hasTestTag("modular_phone_link_blocked"))
        composeRule.onNodeWithTag("modular_phone_link_blocked").assertExists()
        composeRule.onNodeWithText(getString(R.string.modular_phone_link_not_linked)).assertExists()
        composeRule.onNodeWithText(getString(R.string.modular_phone_link_stale_values)).assertExists()
    }

    private fun show(state: ModularPilotState, feedback: ModularSettingWriteFeedback? = null) {
        composeRule.setContent {
            OpenSCQ30Theme(dynamicColor = false) {
                ModularDeviceSettingsScreen(
                    pilotState = state,
                    pendingWrites = emptyMap(),
                    writeFeedback = feedback,
                    onBack = {},
                    onRetry = {},
                    onDisconnect = {},
                    setSettingValues = {},
                )
            }
        }
    }

    private fun hasNode(matcher: SemanticsMatcher): Boolean =
        composeRule.onAllNodes(matcher).fetchSemanticsNodes().isNotEmpty()

    private fun waitFor(matcher: SemanticsMatcher) {
        composeRule.waitUntil(uiTimeoutMillis()) { hasNode(matcher) }
        composeRule.waitForIdle()
    }

    private fun a3954Snapshot(): ModularPilotSnapshot = snapshot(
        model = "A3954",
        firmware = "04.29",
        battery = ModularPilotBattery(device = null, left = 96, right = 98, case = 100),
        catalog = listOf(
            info("firmwareVersionLeft", "deviceInformation", "04.29"),
            info("firmwareVersionRight", "deviceInformation", "04.29"),
            info("batteryLevelLeft", "deviceInformation", "96%"),
            info("batteryLevelRight", "deviceInformation", "98%"),
            info("caseBatteryLevel", "deviceInformation", "100%"),
            info("isChargingLeft", "deviceInformation", "No"),
            info("isChargingRight", "deviceInformation", "No"),
            info("twsStatus", "deviceInformation", "Connected"),
            select(
                "ambientSoundMode",
                "soundModes",
                options = listOf("Normal", "NoiseCanceling", "Transparency"),
                labels = listOf("Normal", "Noise canceling", "Transparency"),
                value = "NoiseCanceling",
            ),
            range("manualNoiseCanceling", "soundModes", min = 1, max = 5, step = 1, value = 5),
            toggle("ldac", "miscellaneous", false),
            toggle("wearingDetection", "miscellaneous", true),
        ),
    )

    private fun a3062Snapshot(
        ambientMode: String,
        noiseCancelingSubmode: String = "Adaptive",
        windNoiseSuppression: Boolean = false,
        peers: List<ModularPilotPeer>? = null,
    ): ModularPilotSnapshot = snapshot(
        model = "A3062",
        firmware = "01.20",
        battery = ModularPilotBattery(device = 80, left = null, right = null, case = null),
        catalog = listOf(
            info("firmwareVersion", "deviceInformation", "01.20"),
            info("batteryLevel", "deviceInformation", "80%"),
            info("isCharging", "deviceInformation", "No"),
            select(
                "ambientSoundMode",
                "soundModes",
                options = listOf("NoiseCanceling", "Transparency", "Normal"),
                labels = listOf("Noise canceling", "Transparency", "Normal"),
                value = ambientMode,
            ),
            select(
                "noiseCancelingMode",
                "soundModes",
                options = listOf("Custom", "Adaptive"),
                labels = listOf("Custom", "Adaptive"),
                value = noiseCancelingSubmode,
            ),
            range("manualNoiseCanceling", "soundModes", min = 1, max = 5, step = 1, value = 5),
            range("manualTransparency", "soundModes", min = 1, max = 5, step = 1, value = 5),
            toggle("windNoiseSuppression", "soundModes", windNoiseSuppression),
            toggle("sideTone", "miscellaneous", true),
        ) + (
            if (peers == null) {
                emptyList()
            } else {
                listOf(toggle("dualConnections", "dualConnections", true))
            }
            ),
        peers = peers,
    )

    private fun a3949Snapshot(
        gestureLabels: List<String> = listOf("Play/pause", "Previous song"),
    ): ModularPilotSnapshot {
        val profiles = listOf("Balanced")
        return snapshot(
            model = "A3949",
            firmware = "01.20",
            battery = ModularPilotBattery(device = null, left = 80, right = 79, case = null),
            catalog = listOf(
                ModularPilotCatalogEntry(
                    settingId = "resetButtonsToDefault",
                    category = "general",
                    kind = ModularPilotSettingKind.ACTION,
                    setting = Setting.Action(),
                    availability = ModularPilotAvailability.Available,
                ),
                toggle("gamingMode", "soundModes", false),
                ModularPilotCatalogEntry(
                    settingId = "presetEqualizerProfile",
                    category = "equalizer",
                    kind = ModularPilotSettingKind.CONTROL,
                    setting = Setting.PresetEqualizerProfileSelect(
                        equalizer = Equalizer(
                            bandHz = List(10) { (100 * (it + 1)).toUShort() },
                            fractionDigits = 1,
                            min = (-6).toShort(),
                            max = 6.toShort(),
                        ),
                        select = Select(profiles, profiles),
                        presets = List(22) { listOf(0.toShort()) },
                        value = profiles.first(),
                    ),
                    availability = ModularPilotAvailability.Available,
                ),
                ModularPilotCatalogEntry(
                    settingId = "volumeAdjustments",
                    category = "equalizer",
                    kind = ModularPilotSettingKind.CONTROL,
                    setting = Setting.EqualizerSetting(
                        setting = Equalizer(
                            bandHz = List(10) { (100 * (it + 1)).toUShort() },
                            fractionDigits = 1,
                            min = (-6).toShort(),
                            max = 6.toShort(),
                        ),
                        readOnly = true,
                        value = List(10) { 0.toShort() },
                    ),
                    availability = ModularPilotAvailability.ReadOnly(
                        ModularPilotAvailabilityReason.MODEL_WITHOUT_WRITE,
                    ),
                ),
                ModularPilotCatalogEntry(
                    settingId = "importCustomEqualizerProfiles",
                    category = "equalizerImportExport",
                    kind = ModularPilotSettingKind.ACTION,
                    setting = Setting.ImportStringSetting(null),
                    availability = ModularPilotAvailability.Available,
                ),
                gesture("leftSinglePress", gestureLabels),
                gesture("rightSinglePress", gestureLabels),
                gesture("leftDoublePress", gestureLabels),
                gesture("rightDoublePress", gestureLabels),
                gesture("leftLongPress", gestureLabels),
                gesture("rightLongPress", gestureLabels),
                toggle("touchTone", "miscellaneous", false),
                info("firmwareVersionLeft", "deviceInformation", "01.20"),
                info("firmwareVersionRight", "deviceInformation", "01.20"),
                info("batteryLevelLeft", "deviceInformation", "80%"),
                info("batteryLevelRight", "deviceInformation", "79%"),
                info("isChargingLeft", "deviceInformation", "No"),
                info("isChargingRight", "deviceInformation", "No"),
                info("twsStatus", "deviceInformation", "Connected"),
                info("hostDevice", "deviceInformation", "Right"),
            ),
        )
    }

    private fun assertSelectedPresetClearOfHorizontalEdgeFades(option: String) {
        val container = composeRule.onNodeWithTag("sound_setting_presetEqualizerProfile").fetchSemanticsNode()
        val chip = composeRule.onNodeWithTag("modular_eq_preset_$option").fetchSemanticsNode()
        val fadePx = 20f * composeRule.activity.resources.displayMetrics.density
        val start = container.positionInRoot.x
        val end = start + container.size.width
        assertTrue(
            "selected factory profile $option stays clear of the start edge fade",
            chip.positionInRoot.x >= start + fadePx - 1f,
        )
        assertTrue(
            "selected factory profile $option stays clear of the end edge fade",
            chip.positionInRoot.x + chip.size.width <= end - fadePx + 1f,
        )
    }

    private fun a3954EqualizerSnapshot(
        firstBand: Short = 0,
        localizedNames: List<String> = listOf("Soundcore Signature", "Acoustic"),
        profiles: List<String> = listOf("SoundcoreSignature", "Acoustic"),
        presetValue: String = profiles.first(),
    ): ModularPilotSnapshot {
        val bands = listOf<UShort>(100u, 200u, 400u, 800u, 1600u, 3200u, 6400u, 12800u)
        return snapshot(
            model = "A3954",
            firmware = "04.29",
            battery = ModularPilotBattery(device = null, left = 96, right = 98, case = 100),
            catalog = listOf(
                info("firmwareVersionLeft", "deviceInformation", "04.29"),
                ModularPilotCatalogEntry(
                    settingId = "presetEqualizerProfile",
                    category = "equalizer",
                    kind = ModularPilotSettingKind.CONTROL,
                    setting = Setting.PresetEqualizerProfileSelect(
                        equalizer = Equalizer(
                            bandHz = bands,
                            fractionDigits = 1,
                            min = (-120).toShort(),
                            max = 134.toShort(),
                        ),
                        select = Select(profiles, localizedNames),
                        presets = profiles.indices.map { index ->
                            if (index == 0) {
                                List(8) { 0.toShort() }
                            } else {
                                listOf(40, 10, 20, 20, 40, 40, 40, 20)
                            }
                        },
                        value = presetValue,
                    ),
                    availability = ModularPilotAvailability.Available,
                ),
                ModularPilotCatalogEntry(
                    settingId = "volumeAdjustments",
                    category = "equalizer",
                    kind = ModularPilotSettingKind.CONTROL,
                    setting = Setting.EqualizerSetting(
                        setting = Equalizer(
                            bandHz = bands,
                            fractionDigits = 1,
                            min = (-120).toShort(),
                            max = 134.toShort(),
                        ),
                        readOnly = false,
                        value = listOf(firstBand) + List(7) { 0.toShort() },
                    ),
                    availability = ModularPilotAvailability.Available,
                ),
            ),
        )
    }

    private fun d1301Snapshot(): ModularPilotSnapshot {
        val days = listOf("Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday")
        return snapshot(
            model = "D1301",
            firmware = "01.91",
            battery = ModularPilotBattery(device = null, left = 100, right = 100, case = null),
            catalog = listOf(
                info("firmwareVersionLeft", "deviceInformation", "01.91"),
                info("firmwareVersionRight", "deviceInformation", "01.91"),
                info("batteryLevelLeft", "deviceInformation", "100%"),
                info("batteryLevelRight", "deviceInformation", "100%"),
                select(
                    "autoSwitchOnceAsleep",
                    "miscellaneous",
                    options = listOf("KeepAudio", "PauseAudio", "PlayLocalAudio"),
                    labels = listOf("Keep audio", "Pause audio", "Play local audio"),
                    value = "PauseAudio",
                ),
                toggle("autoStopTimer", "miscellaneous", false),
                range("autoStopTimerDuration", "miscellaneous", min = 1, max = 240, step = 1, value = 30),
                ModularPilotCatalogEntry(
                    settingId = "createAlarm",
                    category = "alarms",
                    kind = ModularPilotSettingKind.ACTION,
                    setting = Setting.Action(),
                    availability = ModularPilotAvailability.Available,
                ),
                toggle("alarm1Enabled", "alarms", false),
                ModularPilotCatalogEntry(
                    settingId = "alarm1Time",
                    category = "alarms",
                    kind = ModularPilotSettingKind.CONTROL,
                    setting = Setting.TimeOfDay(450),
                    availability = ModularPilotAvailability.Available,
                ),
                ModularPilotCatalogEntry(
                    settingId = "alarm1Repeat",
                    category = "alarms",
                    kind = ModularPilotSettingKind.CONTROL,
                    setting = Setting.MultiSelectSetting(
                        Select(days, days),
                        listOf("Monday", "Friday"),
                    ),
                    availability = ModularPilotAvailability.Available,
                ),
                select(
                    "alarm1WakeUpTune",
                    "alarms",
                    options = listOf("Nature", "Glow", "Rhythm", "Bloom"),
                    labels = listOf("Nature", "Glow", "Rhythm", "Bloom"),
                    value = "Glow",
                ),
                range("alarm1Volume", "alarms", min = 0, max = 100, step = 1, value = 65),
                range("alarm1SnoozeDuration", "alarms", min = 0, max = 10, step = 1, value = 7),
            ),
        )
    }

    private fun gesture(id: String, labels: List<String>) = ModularPilotCatalogEntry(
        settingId = id,
        category = "buttonConfiguration",
        kind = ModularPilotSettingKind.CONTROL,
        setting = Setting.OptionalSelectSetting(
            Select(listOf("PlayPause", "PreviousSong"), labels),
            null,
        ),
        availability = ModularPilotAvailability.Available,
    )

    private fun snapshot(
        model: String,
        firmware: String?,
        battery: ModularPilotBattery,
        catalog: List<ModularPilotCatalogEntry>,
        peers: List<ModularPilotPeer>? = null,
    ) = ModularPilotSnapshot(
        model = model,
        firmware = firmware,
        battery = battery,
        charging = null,
        mode = null,
        modePosition = null,
        modeAvailability = ModularPilotAvailability.Available,
        modeOptions = emptyList(),
        equalizer = null,
        ldac = null,
        catalog = catalog,
        peers = peers,
    )

    private fun info(id: String, category: String, value: String) = ModularPilotCatalogEntry(
        settingId = id,
        category = category,
        kind = ModularPilotSettingKind.INFORMATION,
        setting = Setting.InformationSetting(value, value),
        availability = ModularPilotAvailability.Available,
    )

    private fun toggle(id: String, category: String, value: Boolean) = ModularPilotCatalogEntry(
        settingId = id,
        category = category,
        kind = ModularPilotSettingKind.CONTROL,
        setting = Setting.ToggleSetting(value),
        availability = ModularPilotAvailability.Available,
    )

    private fun range(id: String, category: String, min: Int, max: Int, step: Int, value: Int) =
        ModularPilotCatalogEntry(
            settingId = id,
            category = category,
            kind = ModularPilotSettingKind.CONTROL,
            setting = Setting.I32RangeSetting(Range(min, max, step), value),
            availability = ModularPilotAvailability.Available,
        )

    private fun select(id: String, category: String, options: List<String>, labels: List<String>, value: String) =
        ModularPilotCatalogEntry(
            settingId = id,
            category = category,
            kind = ModularPilotSettingKind.CONTROL,
            setting = Setting.SelectSetting(Select(options, labels), value),
            availability = ModularPilotAvailability.Available,
        )

    private fun readyState(snapshot: ModularPilotSnapshot, sequence: Long = 10, revision: Long = 3, token: Long = 3) =
        ModularPilotState(
            sequence = sequence,
            view = ModularPilotView(
                revision = revision,
                generation = 1,
                connection = ModularPilotConnection.Ready(snapshot),
            ),
            sessionToken = ModularSessionToken(token),
        )

    private fun disconnectedFailure() = ModularPilotFailure.Transport(
        stage = ModularPilotIoStage.RECEIVE,
        failure = ModularPilotTransportFailure.DISCONNECTED,
    )

    private fun requireReadySnapshot(state: ModularPilotState): ModularPilotSnapshot =
        (state.view.connection as ModularPilotConnection.Ready).snapshot

    private fun applyValues(snapshot: ModularPilotSnapshot, values: List<Pair<String, Value>>): ModularPilotSnapshot {
        val byId = values.toMap()
        return snapshot.copy(
            catalog = snapshot.catalog.map { entry ->
                val newValue = byId[entry.settingId] ?: return@map entry
                entry.copy(
                    setting = when (val current = entry.setting) {
                        is Setting.SelectSetting -> {
                            val requested = (newValue as? Value.StringValue)?.value ?: current.value
                            current.copy(value = requested)
                        }

                        is Setting.ToggleSetting -> {
                            val requested = (newValue as? Value.BoolValue)?.value ?: current.value
                            current.copy(value = requested)
                        }

                        is Setting.I32RangeSetting -> {
                            val requested = (newValue as? Value.I32Value)?.value ?: current.value
                            current.copy(value = requested)
                        }

                        is Setting.OptionalSelectSetting -> {
                            val requested = when (newValue) {
                                is Value.OptionalStringValue -> newValue.value
                                is Value.StringValue -> newValue.value
                                else -> current.value
                            }
                            current.copy(value = requested)
                        }

                        else -> current
                    },
                )
            },
        )
    }

    private fun subModeValue(state: ModularPilotState): String? {
        val entry = requireReadySnapshot(state).catalog.firstOrNull { it.settingId == "noiseCancelingMode" }
        return (entry?.setting as? Setting.SelectSetting)?.value
    }
}
