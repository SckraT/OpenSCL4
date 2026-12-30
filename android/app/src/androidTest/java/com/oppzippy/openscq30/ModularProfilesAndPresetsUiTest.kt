package com.oppzippy.openscq30

import android.content.ClipData
import android.content.ClipboardManager
import android.content.res.Configuration
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isToggleable
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.unit.Density
import com.oppzippy.openscq30.features.equalizer.storage.LegacyEqualizerProfile
import com.oppzippy.openscq30.features.modular.ModularPilotAvailability
import com.oppzippy.openscq30.features.modular.ModularPilotBattery
import com.oppzippy.openscq30.features.modular.ModularPilotCatalogEntry
import com.oppzippy.openscq30.features.modular.ModularPilotCommandFailure
import com.oppzippy.openscq30.features.modular.ModularPilotConnection
import com.oppzippy.openscq30.features.modular.ModularPilotEqualizer
import com.oppzippy.openscq30.features.modular.ModularPilotMode
import com.oppzippy.openscq30.features.modular.ModularPilotPresetStopReason
import com.oppzippy.openscq30.features.modular.ModularPilotProfileStoreFailure
import com.oppzippy.openscq30.features.modular.ModularPilotSettingKind
import com.oppzippy.openscq30.features.modular.ModularPilotSnapshot
import com.oppzippy.openscq30.features.modular.ModularPilotState
import com.oppzippy.openscq30.features.modular.ModularPilotStoredPresetResult
import com.oppzippy.openscq30.features.modular.ModularPilotView
import com.oppzippy.openscq30.features.modular.ModularPilotWriteOutcome
import com.oppzippy.openscq30.features.modular.ModularSessionToken
import com.oppzippy.openscq30.lib.bindings.translateSettingId
import com.oppzippy.openscq30.lib.wrapper.Equalizer
import com.oppzippy.openscq30.lib.wrapper.QuickPreset
import com.oppzippy.openscq30.lib.wrapper.QuickPresetField
import com.oppzippy.openscq30.lib.wrapper.Select
import com.oppzippy.openscq30.lib.wrapper.Setting
import com.oppzippy.openscq30.lib.wrapper.Value
import com.oppzippy.openscq30.ui.ModularStoredPresetAction
import com.oppzippy.openscq30.ui.ModularStoredPresetActionTarget
import com.oppzippy.openscq30.ui.ModularStoredPresetFeedback
import com.oppzippy.openscq30.ui.ModularStoredPresetsUiState
import com.oppzippy.openscq30.ui.admitsStoredPresetTarget
import com.oppzippy.openscq30.ui.applyStoredQuickPresetAction
import com.oppzippy.openscq30.ui.applyStoredQuickPresetByName
import com.oppzippy.openscq30.ui.devicesettings.ModularDeviceSettingsScreen
import com.oppzippy.openscq30.ui.reconciledAppliedMark
import com.oppzippy.openscq30.ui.storedPresetTarget
import com.oppzippy.openscq30.ui.theme.OpenSCQ30Theme
import dagger.hilt.android.testing.HiltAndroidTest
import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Compose tests of the standard screen's local profiles, stored quick presets and typed feedback. */
@HiltAndroidTest
class ModularProfilesAndPresetsUiTest : EmptyActivityTestBase() {
    private val profileDocument =
        """[{"name":"Импорт","volumeAdjustments":[-12.0,0.0,3.0,-3.0,0.0,0.0,0.0,0.0]}]"""

    private data class TestState(
        val writes: MutableList<List<Pair<String, Value>>> = mutableListOf(),
        val applied: MutableList<QuickPreset> = mutableListOf(),
        val saved: MutableList<String> = mutableListOf(),
        val fieldEdits: MutableList<Triple<String, String, Boolean>> = mutableListOf(),
        val deleted: MutableList<String> = mutableListOf(),
    )

    private fun profileSnapshot(profileStoreFailure: ModularPilotProfileStoreFailure? = null): ModularPilotSnapshot =
        ModularPilotSnapshot(
            model = "A3954",
            firmware = "04.29",
            battery = ModularPilotBattery(device = null, left = 96, right = 98, case = 100),
            charging = false,
            mode = null,
            modePosition = null,
            catalog = listOf(
                select("ambientSoundMode", "soundModes", listOf("Normal", "NoiseCanceling"), "Normal"),
                ModularPilotCatalogEntry(
                    settingId = "volumeAdjustments",
                    category = "equalizer",
                    kind = ModularPilotSettingKind.CONTROL,
                    setting = Setting.EqualizerSetting(
                        setting = Equalizer(
                            bandHz = listOf(100, 200, 400, 800, 1600, 3200, 6400, 12800).map { it.toUShort() },
                            fractionDigits = 1,
                            min = -120,
                            max = 134,
                        ),
                        readOnly = false,
                        value = List(8) { 0 },
                    ),
                    availability = ModularPilotAvailability.Available,
                ),
                ModularPilotCatalogEntry(
                    settingId = "customEqualizerProfile",
                    category = "equalizerImportExport",
                    kind = ModularPilotSettingKind.CONTROL,
                    setting = Setting.ModifiableSelectSetting(
                        setting = Select(listOf("Дом"), listOf("Дом")),
                        value = "Дом",
                    ),
                    availability = ModularPilotAvailability.Available,
                ),
                ModularPilotCatalogEntry(
                    settingId = "importCustomEqualizerProfiles",
                    category = "equalizerImportExport",
                    kind = ModularPilotSettingKind.ACTION,
                    setting = Setting.ImportStringSetting(null),
                    availability = ModularPilotAvailability.Available,
                ),
                ModularPilotCatalogEntry(
                    settingId = "exportCustomEqualizerProfiles",
                    category = "equalizerImportExport",
                    kind = ModularPilotSettingKind.CONTROL,
                    setting = Setting.MultiSelectSetting(
                        setting = Select(listOf("Дом"), listOf("Дом")),
                        values = listOf("Дом"),
                    ),
                    availability = ModularPilotAvailability.Available,
                ),
                ModularPilotCatalogEntry(
                    settingId = "exportCustomEqualizerProfilesOutput",
                    category = "equalizerImportExport",
                    kind = ModularPilotSettingKind.INFORMATION,
                    setting = Setting.InformationSetting(
                        """[{"name":"Дом","volumeAdjustments":[0.0,0.0,0.0,0.0,0.0,0.0,0.0,0.0]}]""",
                        "profiles",
                    ),
                    availability = ModularPilotAvailability.Available,
                ),
            ),
            profileStoreFailure = profileStoreFailure,
        )

    private fun select(id: String, category: String, options: List<String>, value: String) = ModularPilotCatalogEntry(
        settingId = id,
        category = category,
        kind = ModularPilotSettingKind.CONTROL,
        setting = Setting.SelectSetting(Select(options, options), value),
        availability = ModularPilotAvailability.Available,
    )

    private fun readyState(snapshot: ModularPilotSnapshot, token: Long = 3) = ModularPilotState(
        sequence = 10,
        view = ModularPilotView(
            revision = 3,
            generation = 1,
            connection = ModularPilotConnection.Ready(snapshot),
        ),
        sessionToken = ModularSessionToken(token),
    )

    private fun show(
        state: ModularPilotState,
        test: TestState = TestState(),
        storedPresets: List<QuickPreset> = emptyList(),
        feedback: ModularStoredPresetFeedback? = null,
        legacyProfiles: List<LegacyEqualizerProfile> = emptyList(),
        russian: Boolean = false,
        largeFont: Boolean = false,
        onDismissFeedback: () -> Unit = {},
    ) {
        val activity = composeRule.activity
        val russianContext = if (russian) {
            activity.createConfigurationContext(
                Configuration(activity.resources.configuration).apply {
                    setLocale(Locale.forLanguageTag("ru"))
                },
            )
        } else {
            null
        }
        composeRule.setContent {
            val content: @androidx.compose.runtime.Composable () -> Unit = {
                val density = LocalDensity.current
                OpenSCQ30Theme(dynamicColor = false) {
                    CompositionLocalProvider(
                        LocalDensity provides Density(density.density, if (largeFont) 2f else density.fontScale),
                    ) {
                        ModularDeviceSettingsScreen(
                            pilotState = state,
                            pendingWrites = emptyMap(),
                            writeFeedback = null,
                            onBack = {},
                            onRetry = {},
                            onDisconnect = {},
                            setSettingValues = { test.writes += it },
                            storedPresets = storedPresets,
                            storedPresetFeedback = feedback,
                            onApplyStoredQuickPreset = { test.applied += it },
                            onSaveQuickPreset = { test.saved += it },
                            onSetQuickPresetFieldEnabled = { preset, settingId, enabled ->
                                test.fieldEdits += Triple(preset.name, settingId, enabled)
                            },
                            onDeleteQuickPreset = { test.deleted += it.name },
                            onDismissStoredPresetFeedback = onDismissFeedback,
                            legacyEqualizerProfiles = legacyProfiles,
                        )
                    }
                }
            }
            if (russianContext != null) {
                CompositionLocalProvider(
                    LocalConfiguration provides russianContext.resources.configuration,
                    LocalResources provides russianContext.resources,
                    content = content,
                )
            } else {
                content()
            }
        }
    }

    private fun hasNode(matcher: androidx.compose.ui.test.SemanticsMatcher): Boolean =
        composeRule.onAllNodes(matcher).fetchSemanticsNodes().isNotEmpty()

    private fun waitFor(matcher: androidx.compose.ui.test.SemanticsMatcher) {
        composeRule.waitUntil(uiTimeoutMillis()) { hasNode(matcher) }
        composeRule.waitForIdle()
    }

    private fun openDeviceAction(label: String, scroll: Boolean = false) {
        composeRule.onNodeWithContentDescription(getString(R.string.sound_overview_device_actions)).performClick()
        waitFor(hasText(label))
        val node = composeRule.onNodeWithText(label)
        if (scroll) node.performScrollTo()
        node.performClick()
        composeRule.waitForIdle()
    }

    @Test
    fun profilesPageAppliesMigratesImportsExportsAndSavesProfiles() {
        val test = TestState()
        val legacy = LegacyEqualizerProfile("Старый", 10, -20, 30, -40, 50, 60, 70, 80)
        show(
            readyState(profileSnapshot()),
            test = test,
            legacyProfiles = listOf(legacy),
        )

        openDeviceAction(getString(R.string.sound_profile_saved_profiles))
        waitFor(hasText(getString(R.string.sound_profile_saved_profiles)))
        composeRule.onNodeWithText("Дом").performClick()
        assertEquals(
            listOf("customEqualizerProfile" to Value.StringValue("Дом")),
            test.writes.last(),
        )

        // The manual legacy Room profile moves through the shared import document.
        composeRule.onNodeWithText(getString(R.string.sound_profile_migrate_all)).performScrollTo().performClick()
        val migrated = test.writes.last().single()
        assertEquals("importCustomEqualizerProfiles", migrated.first)
        assertTrue((migrated.second as Value.StringValue).value.contains("Старый"))

        // Export selection/copy and import preview from the clipboard.
        composeRule.onNodeWithText(getString(R.string.sound_profile_transfer_title)).performScrollTo().performClick()
        waitFor(hasText(getString(R.string.sound_profile_paste)))
        composeRule.onNode(hasText("Дом") and isToggleable()).performScrollTo().performClick()
        val clipboard = composeRule.activity.getSystemService(ClipboardManager::class.java)
        clipboard.setPrimaryClip(ClipData.newPlainText("profiles", profileDocument))
        composeRule.onNodeWithText(getString(R.string.sound_profile_paste)).performScrollTo().performClick()
        waitFor(hasText(getString(R.string.sound_profile_import_preview_title)))
        composeRule.onNodeWithText("Импорт").assertExists()
        val importButton = composeRule.activity.resources.getQuantityString(
            R.plurals.sound_profile_import_button,
            1,
            1,
        )
        composeRule.onNodeWithText(importButton).performClick()
        val imported = test.writes.last().single()
        assertEquals("importCustomEqualizerProfiles", imported.first)
        assertTrue((imported.second as Value.StringValue).value.contains("Импорт"))

        composeRule.onNodeWithText(getString(R.string.sound_profile_copy)).performScrollTo().performClick()
        assertTrue(clipboard.primaryClip?.getItemAt(0)?.text?.toString()?.contains("Дом") == true)

        // Saving the current curve opens the shared save dialog and submits the Add command.
        composeRule.onNodeWithText(getString(R.string.sound_profile_save)).performScrollTo().performClick()
        waitFor(hasSetTextAction())
        composeRule.onNode(hasSetTextAction()).performTextInput("Новый")
        composeRule.onNodeWithText(getString(R.string.sound_profile_save_short)).performClick()
        val saved = test.writes.last().single()
        assertEquals("customEqualizerProfile", saved.first)
        val command = (saved.second as Value.ModifiableSelectCommand).value
        assertTrue(command is com.oppzippy.openscq30.lib.wrapper.ModifiableSelectCommandInner.Add)
        assertEquals("Новый", (command as com.oppzippy.openscq30.lib.wrapper.ModifiableSelectCommandInner.Add).name)
    }

    @Test
    fun presetsPageAppliesEditsLoadCurrentCreatesAndDeletesStoredPresets() {
        val test = TestState()
        val preset = QuickPreset(
            name = "Пресет",
            fields = listOf(
                QuickPresetField("ambientSoundMode", Value.StringValue("Normal"), true),
            ),
        )
        show(
            readyState(profileSnapshot()),
            test = test,
            storedPresets = listOf(preset),
        )

        openDeviceAction(getString(R.string.quick_presets))
        waitFor(hasTestTag("sound_preset_Пресет"))
        composeRule.onNodeWithText(getString(R.string.sound_preset_apply)).performScrollTo().performClick()
        assertEquals(listOf(preset), test.applied)

        composeRule.onNodeWithContentDescription(getString(R.string.sound_preset_more, "Пресет")).performClick()
        waitFor(hasText(getString(R.string.sound_preset_edit)))
        composeRule.onNodeWithText(getString(R.string.sound_preset_edit)).performClick()
        waitFor(hasTestTag("sound_preset_editor"))
        composeRule.onNodeWithText(getString(R.string.sound_preset_load_title)).performClick()
        waitFor(hasText(getString(R.string.sound_preset_load_message)))
        composeRule.onNodeWithText(getString(R.string.sound_preset_load)).performClick()
        assertEquals(listOf("Пресет"), test.saved)
        composeRule.onNode(isToggleable() and hasText(translateSettingId("ambientSoundMode"))).performClick()
        assertEquals(
            listOf(Triple("Пресет", "ambientSoundMode", false)),
            test.fieldEdits,
        )
        composeRule.onNodeWithContentDescription(getString(R.string.back)).performClick()
        waitFor(hasTestTag("sound_preset_Пресет"))

        composeRule.onNodeWithText(getString(R.string.sound_preset_create)).performScrollTo().performClick()
        waitFor(hasSetTextAction())
        composeRule.onNode(hasSetTextAction()).performTextInput("Второй")
        composeRule.onNodeWithText(getString(R.string.create)).performClick()
        assertEquals(listOf("Пресет", "Второй"), test.saved)

        composeRule.onNodeWithContentDescription(getString(R.string.sound_preset_more, "Пресет")).performClick()
        waitFor(hasText(getString(R.string.delete)))
        composeRule.onNodeWithText(getString(R.string.delete)).performClick()
        waitFor(hasText(getString(R.string.sound_preset_delete_title)))
        composeRule.onAllNodesWithText(getString(R.string.delete)).onLast().performClick()
        assertEquals(listOf("Пресет"), test.deleted)
    }

    @Test
    fun theApplyActionCarriesTheDisplayedRecordVersion() {
        val test = TestState()
        val preset = QuickPreset(
            name = "Пресет",
            fields = listOf(
                QuickPresetField("ambientSoundMode", Value.StringValue("Normal"), true),
            ),
            revision = 3L,
        )
        show(
            readyState(profileSnapshot()),
            test = test,
            storedPresets = listOf(preset),
        )

        openDeviceAction(getString(R.string.quick_presets))
        waitFor(hasTestTag("sound_preset_Пресет"))
        composeRule.onNodeWithText(getString(R.string.sound_preset_apply)).performScrollTo().performClick()
        assertEquals(
            "the action carries the record version the card displayed",
            listOf(preset),
            test.applied,
        )
    }

    @Test
    fun anActionOfAnOlderCompositionIsNotAdmittedWhileTheFreshOneCarriesTheDisplayedVersion() {
        val preset = QuickPreset(
            name = "Пресет",
            fields = listOf(
                QuickPresetField("ambientSoundMode", Value.StringValue("Normal"), true),
            ),
            revision = 3L,
        )
        val edited = preset.copy(revision = 5L)
        val state = mutableStateOf(
            ModularStoredPresetsUiState(model = "A3954", presets = listOf(preset), generation = 1L),
        )
        val admitted = mutableListOf<ModularStoredPresetActionTarget>()
        val confirmedDeletes = mutableListOf<ModularStoredPresetActionTarget>()
        // Every composition keeps the action it built, exactly like a card that is still on screen: the
        // screen resolves the name in the list that composition displays, and the action carries the
        // identity of that record.
        val composedActions = mutableListOf<(String) -> Unit>()
        composeRule.setContent {
            OpenSCQ30Theme(dynamicColor = false) {
                val displayed = state.value
                // The production action builder of the root screen. The view model applies the shared
                // admission rule; this test does not raise the root view model, so it applies the same
                // rule here.
                val onApplyStoredQuickPreset = displayed.applyStoredQuickPresetAction { target ->
                    if (state.value.admitsStoredPresetTarget(target)) {
                        admitted += target
                    }
                }
                val applyDisplayed: (String) -> Unit =
                    displayed.presets.applyStoredQuickPresetByName(onApplyStoredQuickPreset)
                SideEffect { composedActions += applyDisplayed }
                ModularDeviceSettingsScreen(
                    pilotState = readyState(profileSnapshot()),
                    pendingWrites = emptyMap(),
                    writeFeedback = null,
                    onBack = {},
                    onRetry = {},
                    onDisconnect = {},
                    setSettingValues = {},
                    storedPresets = displayed.presets,
                    onApplyStoredQuickPreset = onApplyStoredQuickPreset,
                    onSaveQuickPreset = {},
                    onSetQuickPresetFieldEnabled = { _, _, _ -> },
                    onDeleteQuickPreset = { shown ->
                        confirmedDeletes += requireNotNull(displayed.storedPresetTarget(shown))
                    },
                    onDismissStoredPresetFeedback = {},
                    legacyEqualizerProfiles = emptyList(),
                )
            }
        }

        openDeviceAction(getString(R.string.quick_presets))
        waitFor(hasTestTag("sound_preset_Пресет"))
        composeRule.onNodeWithText(getString(R.string.sound_preset_apply)).performScrollTo().performClick()
        assertEquals(listOf(3L), admitted.map { it.revision })

        composeRule.onNodeWithContentDescription(getString(R.string.sound_preset_more, "Пресет")).performClick()
        waitFor(hasText(getString(R.string.delete)))
        composeRule.onNodeWithText(getString(R.string.delete)).performClick()
        waitFor(hasText(getString(R.string.sound_preset_delete_title)))

        // Replace the record while confirmation is open. The callback keeps both original identities.
        state.value = state.value.copy(presets = listOf(edited), generation = 2L)
        composeRule.waitForIdle()
        composeRule.onAllNodesWithText(getString(R.string.delete)).onLast().performClick()
        assertEquals(3L, confirmedDeletes.single().revision)
        assertEquals(1L, confirmedDeletes.single().generation)

        // The action of the older composition still resolves the version it displayed, so the admission
        // rule refuses it instead of applying the record the store holds now.
        composedActions.first()("Пресет")
        assertEquals(
            "an action of an older composition is not admitted",
            listOf(3L),
            admitted.map { it.revision },
        )

        composeRule.onNodeWithText(getString(R.string.sound_preset_apply)).performScrollTo().performClick()
        assertEquals(listOf(3L, 5L), admitted.map { it.revision })
    }

    @Test
    fun editingTheAppliedPresetRemovesItsAppliedMarkInCompose() {
        val state = mutableStateOf(
            ModularStoredPresetsUiState(
                model = "A3954",
                presets = listOf(
                    QuickPreset(
                        name = "Пресет",
                        fields = listOf(
                            QuickPresetField("ambientSoundMode", Value.StringValue("Normal"), true),
                        ),
                        revision = 3L,
                    ),
                ),
                lastApplied = "Пресет",
                lastAppliedRevision = 3L,
            ),
        )
        val fieldEdits = mutableListOf<Triple<String, String, Boolean>>()
        composeRule.setContent {
            OpenSCQ30Theme(dynamicColor = false) {
                ModularDeviceSettingsScreen(
                    pilotState = readyState(profileSnapshot()),
                    pendingWrites = emptyMap(),
                    writeFeedback = null,
                    onBack = {},
                    onRetry = {},
                    onDisconnect = {},
                    setSettingValues = {},
                    storedPresets = state.value.presets,
                    lastAppliedStoredPreset = state.value.lastApplied,
                    onApplyStoredQuickPreset = {},
                    onSaveQuickPreset = {},
                    onSetQuickPresetFieldEnabled = { preset, settingId, enabled ->
                        val name = preset.name
                        fieldEdits += Triple(name, settingId, enabled)
                        // The edited record publishes a new version. The reloaded state is reconciled
                        // by the production rule, so this check cannot pass on a clearing the screen
                        // does not perform itself.
                        val reloaded = listOf(
                            QuickPreset(
                                name = name,
                                fields = listOf(
                                    QuickPresetField(settingId, Value.StringValue("Normal"), enabled),
                                ),
                                revision = 4L,
                            ),
                        )
                        state.value = state.value.copy(presets = reloaded).reconciledAppliedMark(reloaded)
                    },
                    onDeleteQuickPreset = {},
                    onDismissStoredPresetFeedback = {},
                    legacyEqualizerProfiles = emptyList(),
                )
            }
        }
        openDeviceAction(getString(R.string.quick_presets))
        waitFor(hasTestTag("sound_preset_Пресет"))
        composeRule.onNodeWithText(getString(R.string.sound_preset_applied)).assertExists()
        composeRule.onNodeWithText(getString(R.string.sound_preset_last_applied)).assertExists()

        composeRule.onNodeWithContentDescription(getString(R.string.sound_preset_more, "Пресет")).performClick()
        waitFor(hasText(getString(R.string.sound_preset_edit)))
        composeRule.onNodeWithText(getString(R.string.sound_preset_edit)).performClick()
        waitFor(hasTestTag("sound_preset_editor"))
        composeRule.onNode(isToggleable() and hasText(translateSettingId("ambientSoundMode"))).performClick()
        assertEquals(listOf(Triple("Пресет", "ambientSoundMode", false)), fieldEdits)
        composeRule.onNodeWithContentDescription(getString(R.string.back)).performClick()
        waitFor(hasTestTag("sound_preset_Пресет"))

        composeRule.onNodeWithText(getString(R.string.sound_preset_apply)).assertExists()
        composeRule.onNodeWithText(getString(R.string.sound_preset_last_applied)).assertDoesNotExist()
        assertFalse(
            "the applied mark disappears after the applied preset is edited",
            composeRule.onAllNodes(hasText(getString(R.string.sound_preset_applied)))
                .fetchSemanticsNodes().isNotEmpty(),
        )
    }

    @Test
    fun stoppedPresetCardShowsReadBackMismatchReasonConfirmedFieldsAndOmittedCount() {
        val snapshot = profileSnapshot().copy(
            mode = ModularPilotMode.NORMAL,
            modePosition = 6,
            equalizer = ModularPilotEqualizer(
                presetId = 5,
                gainsTenths = listOf(10, 0, -10, 0, 0, 0, 0, 0),
                minGainTenths = -120,
                maxGainTenths = 134,
                availability = ModularPilotAvailability.Available,
            ),
        )
        val result = ModularPilotStoredPresetResult(
            outcome = ModularPilotWriteOutcome.Failed(
                ModularPilotCommandFailure.PresetStopped(
                    confirmed = snapshot,
                    reason = ModularPilotPresetStopReason.ReadBackMismatch,
                ),
            ),
            omittedFields = 3,
            presetRevision = 0L,
        )
        show(
            readyState(snapshot),
            feedback = ModularStoredPresetFeedback.Result(
                "Пресет",
                ModularStoredPresetAction.APPLY,
                result,
            ),
        )
        composeRule.onNodeWithText(getString(R.string.modular_preset_stop_read_back_mismatch), substring = true)
            .assertExists()
        composeRule.onNodeWithText(
            getString(R.string.modular_preset_confirmed_mode, getString(R.string.modular_pilot_mode_normal)),
            substring = true,
        ).assertExists()
        composeRule.onNodeWithText(
            getString(R.string.modular_preset_confirmed_curve, "1.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 0.0"),
            substring = true,
        ).assertExists()
        composeRule.onNodeWithText(getString(R.string.modular_preset_omitted_fields, 3), substring = true)
            .assertExists()
    }

    @Test
    fun stoppedPresetCardShowsInterruptedReasonAndEmptyConfirmedFields() {
        val snapshot = profileSnapshot().copy(
            mode = ModularPilotMode.NORMAL,
            modePosition = 6,
        )
        val interrupted = ModularPilotStoredPresetResult(
            outcome = ModularPilotWriteOutcome.Failed(
                ModularPilotCommandFailure.PresetStopped(
                    confirmed = snapshot.copy(mode = null, equalizer = null),
                    reason = ModularPilotPresetStopReason.ConfirmationInterrupted(
                        mayHaveWritten = true,
                        failure = com.oppzippy.openscq30.features.modular.ModularPilotFailure.Closed,
                    ),
                ),
            ),
            omittedFields = 0,
            presetRevision = 0L,
        )
        show(
            readyState(snapshot),
            feedback = ModularStoredPresetFeedback.Result(
                "Пресет",
                ModularStoredPresetAction.APPLY,
                interrupted,
            ),
        )
        composeRule.onNodeWithText(getString(R.string.modular_preset_stop_interrupted), substring = true)
            .assertExists()
        composeRule.onNodeWithText(getString(R.string.modular_preset_confirmed_none), substring = true)
            .assertExists()
    }

    @Test
    fun unreadableProfileStoreShowsItsTypedCauseInsteadOfAnEmptyLibrary() {
        show(readyState(profileSnapshot(profileStoreFailure = ModularPilotProfileStoreFailure.UNREADABLE)))
        composeRule.onNodeWithText(getString(R.string.modular_profile_store_unreadable)).assertExists()
    }

    @Test
    fun profilesAndPresetsRemainUsableInRussianWithLargeFont() {
        val activity = composeRule.activity
        val russian = activity.createConfigurationContext(
            Configuration(activity.resources.configuration).apply {
                setLocale(Locale.forLanguageTag("ru"))
            },
        )
        show(
            readyState(profileSnapshot()),
            storedPresets = listOf(
                QuickPreset(
                    "Пресет",
                    listOf(QuickPresetField("ambientSoundMode", Value.StringValue("Normal"), true)),
                ),
            ),
            russian = true,
            largeFont = true,
        )
        composeRule.onNodeWithContentDescription(russian.getString(R.string.sound_overview_device_actions))
            .performClick()
        waitFor(hasText(russian.getString(R.string.sound_profile_saved_profiles)))
        composeRule.onNodeWithText(russian.getString(R.string.sound_profile_saved_profiles)).performClick()
        waitFor(hasText(russian.getString(R.string.sound_profile_save)))
        assertTrue(
            composeRule.onAllNodesWithText(russian.getString(R.string.sound_profile_saved_profiles))
                .fetchSemanticsNodes().isNotEmpty(),
        )
        composeRule.onNodeWithText(russian.getString(R.string.sound_profile_save)).performScrollTo().assertExists()
    }
}
