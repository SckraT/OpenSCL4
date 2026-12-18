package com.oppzippy.openscq30.features.modular

import com.oppzippy.openscq30.lib.bindings.clientSettingsPresentation
import com.oppzippy.openscq30.lib.bindings.translateValue
import com.oppzippy.openscq30.lib.wrapper.Select
import com.oppzippy.openscq30.lib.wrapper.Setting
import com.oppzippy.openscq30.lib.wrapper.Value
import com.oppzippy.openscq30.widget.SettingWidgetState
import com.oppzippy.openscq30.widget.WidgetSetting
import com.oppzippy.openscq30.widget.modularWidgetRows
import com.oppzippy.openscq30.widget.toWidgetState
import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * A3955 immersive experience as a write-only choice at the Kotlin boundary (#470).
 *
 * The action carries only its offered choices. It never carries a selected or
 * current mode: selecting a choice writes an action, and the ACK is not a
 * read-back. The Compose content, notification and widget projections all keep
 * that absence instead of displaying a fake current mode.
 */
class ModularA3955ImmersiveTest {
    private val choices = Select(
        options = listOf("Disabled", "GamingMode", "MovieMode"),
        localizedOptions = listOf("Disabled", "Gaming mode", "Movie mode"),
    )

    private fun entry(availability: ModularPilotAvailability = ModularPilotAvailability.Available) =
        ModularPilotCatalogEntry(
            settingId = "immersiveExperience",
            category = "miscellaneous",
            kind = ModularPilotSettingKind.ACTION,
            setting = Setting.ActionSelectSetting(choices),
            availability = availability,
        )

    private fun snapshot(catalog: List<ModularPilotCatalogEntry>) = ModularPilotSnapshot(
        model = "A3955",
        firmware = "01.61",
        battery = ModularPilotBattery(device = null, left = 100, right = 100, case = 60),
        charging = null,
        mode = null,
        modePosition = null,
        modeAvailability = ModularPilotAvailability.Available,
        modeOptions = emptyList(),
        equalizer = null,
        ldac = null,
        catalog = catalog,
    )

    private fun readySurface(catalog: List<ModularPilotCatalogEntry>, writable: Boolean = true) =
        ModularPilotSurface.Ready(
            deviceLabel = "A3955",
            firmware = "01.61",
            mode = null,
            equalizerGains = null,
            ldac = null,
            ldacAvailability = null,
            writable = writable,
            revision = 11L,
            catalog = catalog,
        )

    @Test
    fun theActionSelectContractCarriesChoicesButNoSelectedMode() {
        val setting = Setting.ActionSelectSetting(choices)
        assertEquals(Value.OptionalStringValue(null), setting.toValue())
        val json = Json.encodeToString<Setting>(setting)
        assertTrue(json.contains("\"type\":\"actionSelect\""))
        assertFalse("no option may be serialized as a selected value: $json", json.contains("\"value\""))
        assertTrue(json.contains("\"Disabled\"") && json.contains("\"GamingMode\"") && json.contains("\"MovieMode\""))
    }

    @Test
    fun theGeneratedBindingTranslatesTheActionAsUnknownWithoutEchoingAChoice() {
        val setting = Setting.ActionSelectSetting(choices)
        val translated = translateValue(setting, setting.toValue())
        assertEquals(
            "the binding's display placeholder is the shared absence, not a mode",
            translateValue(null, Value.OptionalStringValue(null)),
            translated,
        )
        for (choice in listOf("Disabled", "Gaming mode", "Movie mode")) {
            assertFalse(
                "translation never echoes the chosen action '$choice': $translated",
                translated.contains(choice),
            )
        }
        val presentation = clientSettingsPresentation(mapOf("immersiveExperience" to setting), emptyList())
        assertTrue(
            "the shared presentation does not hide or disable the available action",
            presentation.controls["immersiveExperience"] == null,
        )
    }

    @Test
    fun composeContentPublishesTheActionWithoutInventingACurrentMode() {
        val content = snapshot(listOf(entry())).toDeviceSettingsContent()
        val entry = content.byCategory.getValue("miscellaneous").single()
        assertEquals("immersiveExperience", entry.first)
        assertTrue(entry.second is Setting.ActionSelectSetting)
        val action = entry.second as Setting.ActionSelectSetting
        assertEquals(choices, action.setting)
        assertNotNull("the shared presentation keeps the action available", content.availability["immersiveExperience"])
        assertNull(
            "an unknown action has no direction dependency that hides it",
            content.controls["immersiveExperience"],
        )
        assertTrue(content.settings.any { it.first == "immersiveExperience" })
    }

    @Test
    fun notificationAndWidgetKeepTheActionAsUnknownChoices() {
        val catalog = listOf(entry())
        val ready = readySurface(catalog)
        val content = modularNotificationContent(
            surface = ready,
            featuredSettingIds = listOf("immersiveExperience"),
            slotNames = emptyList(),
            existingPresetNames = emptySet(),
        )
        assertEquals(listOf("immersiveExperience"), content.featuredSettingIds)

        val rows = modularWidgetRows(listOf("immersiveExperience"), ready)
        val row = rows.single()
        assertTrue("an available action is offered as a control", row is WidgetSetting.Editable)
        val setting = (row as WidgetSetting.Editable).setting
        assertTrue(setting is Setting.ActionSelectSetting)
        assertEquals(choices, (setting as Setting.ActionSelectSetting).setting)

        val revision = ModularPilotSurfaceRevision(3L, ModularSessionToken(9L), 11L)
        val widget = ready.toWidgetState(revision, rows)
        val json = Json.encodeToString<SettingWidgetState>(widget)
        assertTrue("the persisted widget keeps the typed action row: $json", json.contains("\"actionSelect\""))
        assertFalse("the persisted widget never stores a chosen mode: $json", json.contains("\"value\""))

        val reconnecting = ModularPilotSurface.Reconnecting(
            deviceLabel = "A3955",
            firmware = "01.61",
            mode = null,
            equalizerGains = null,
            ldac = null,
            failure = ModularPilotFailure.Closed,
            revision = 11L,
            catalog = catalog,
        )
        assertTrue(
            "recovery offers no write control for the unknown action",
            modularWidgetRows(listOf("immersiveExperience"), reconnecting).single() is WidgetSetting.Blocked,
        )
    }
}
