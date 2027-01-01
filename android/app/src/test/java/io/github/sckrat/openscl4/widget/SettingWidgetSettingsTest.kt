package io.github.sckrat.openscl4.widget

import io.github.sckrat.openscl4.features.modular.SessionAvailability
import io.github.sckrat.openscl4.features.modular.SessionAvailabilityReason
import io.github.sckrat.openscl4.features.modular.SessionCatalogEntry
import io.github.sckrat.openscl4.features.modular.SessionSettingKind
import io.github.sckrat.openscl4.lib.bindings.AvailabilityReason
import io.github.sckrat.openscl4.lib.wrapper.Select
import io.github.sckrat.openscl4.lib.wrapper.Setting
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SettingWidgetSettingsTest {
    private fun widgetSettings(selected: List<String>, settings: Map<String, Setting>): List<WidgetSetting> {
        val reason = SessionAvailabilityReason.REQUIRES_BOTH_EARBUDS
        val entries = settings.map { (id, value) ->
            val admission = when {
                "twsStatus" !in settings -> SessionAvailability.Available
                id == "ldac" -> SessionAvailability.ReadOnly(reason)
                id == "volumeAdjustments" -> SessionAvailability.Unavailable(reason)
                else -> SessionAvailability.Available
            }
            SessionCatalogEntry(id, "sound", SessionSettingKind.CONTROL, value, admission)
        }
        return modularWidgetRows(selected, entries, writable = true)
    }

    private fun select(vararg options: String, value: String): Setting = Setting.SelectSetting(
        Select(options.toList(), options.toList()),
        value,
    )

    private val musicMode = Setting.ToggleSetting(true)

    private fun spatialAudio(musicMode: Boolean, mode: String): Map<String, Setting> = mapOf(
        "spatialAudio" to Setting.ToggleSetting(true),
        "spatialAudioMusicMode" to Setting.ToggleSetting(musicMode),
        "spatialAudioMode" to select("Music", "Podcast", value = mode),
    )

    @Test
    fun theMusicModeIsHiddenWhileSpatialAudioIsOff() {
        val values = mapOf(
            "spatialAudio" to Setting.ToggleSetting(false),
            "spatialAudioMode" to select("Music", "Podcast", value = "Music"),
            "spatialAudioMusicMode" to musicMode,
        )

        assertTrue(widgetSettings(listOf("spatialAudioMusicMode"), values).isEmpty())
    }

    @Test
    fun theMusicModeIsEditableWhileSpatialAudioIsOn() {
        assertEquals(
            listOf(WidgetSetting.Editable("spatialAudioMusicMode", musicMode)),
            widgetSettings(listOf("spatialAudioMusicMode"), spatialAudio(musicMode = true, mode = "Music")),
        )
    }

    @Test
    fun theMusicModeIsHiddenWhenTheAudioModeIsNotMusic() {
        assertTrue(
            widgetSettings(listOf("spatialAudioMusicMode"), spatialAudio(musicMode = true, mode = "Podcast"))
                .isEmpty(),
        )
    }

    @Test
    fun availabilityWithOneEarbudKeepsTheValueAndItsReason() {
        val settings = mapOf(
            "twsStatus" to Setting.InformationSetting("Disconnected", "Disconnected"),
            "ldac" to Setting.ToggleSetting(true),
        )

        assertEquals(
            listOf(
                WidgetSetting.ReadOnly(
                    "ldac",
                    Setting.ToggleSetting(true),
                    AvailabilityReason.REQUIRES_BOTH_EARBUDS,
                ),
            ),
            widgetSettings(listOf("ldac"), settings),
        )
    }

    @Test
    fun anUnavailableSettingShowsOnlyTheReason() {
        val settings = mapOf(
            "twsStatus" to Setting.InformationSetting("Disconnected", "Disconnected"),
            "volumeAdjustments" to Setting.ToggleSetting(true),
        )

        assertEquals(
            listOf(WidgetSetting.Blocked("volumeAdjustments", AvailabilityReason.REQUIRES_BOTH_EARBUDS)),
            widgetSettings(listOf("volumeAdjustments"), settings),
        )
    }

    @Test
    fun aCachedSnapshotFromAnOlderVersionOffersNoControls() {
        val oldState = """
            {
              "type": "com.oppzippy.openscq30.widget.SettingWidgetState.Connected",
              "deviceName": "Liberty 4 Pro",
              "settings": [],
              "snapshot": []
            }
        """.trimIndent()

        assertEquals(
            SettingWidgetState.Disconnected(),
            decodeWidgetState(oldState),
        )
    }

    @Test
    fun availableSettingsKeepTheirControl() {
        val settings = mapOf("wearingDetection" to Setting.ToggleSetting(true))

        assertEquals(
            listOf(WidgetSetting.Editable("wearingDetection", Setting.ToggleSetting(true))),
            widgetSettings(listOf("wearingDetection"), settings),
        )
    }

    @Test
    fun settingsTheDeviceDoesNotReportAreSkipped() {
        assertTrue(widgetSettings(listOf("somethingNew"), spatialAudio(musicMode = true, mode = "Music")).isEmpty())
    }

    @Test
    fun everyWidgetRowUsesAnExplicitPackageIndependentDiscriminator() {
        val toggle = Setting.ToggleSetting(true)
        val reason = AvailabilityReason.REQUIRES_BOTH_EARBUDS
        val rows = listOf(
            WidgetSetting.Editable("editable", toggle),
            WidgetSetting.Information("information", toggle),
            WidgetSetting.ReadOnly("readonly", toggle, reason),
            WidgetSetting.Blocked("blocked", reason),
        )
        assertEquals(
            listOf("editable", "information", "read-only", "blocked"),
            rows.map {
                val json = Json.encodeToString<WidgetSetting>(it)
                assertFalse(json.contains("com.oppzippy"))
                assertEquals(it, Json.decodeFromString<WidgetSetting>(json))
                Json.parseToJsonElement(json).jsonObject.getValue("type").jsonPrimitive.content
            },
        )
    }

    @Test
    fun cachedRowsKeepAvailabilityAndIgnoreUnrelatedSettings() {
        val snapshot = mapOf(
            "twsStatus" to Setting.InformationSetting("Disconnected", "Disconnected"),
            "ldac" to Setting.ToggleSetting(true),
            "wearingDetection" to Setting.ToggleSetting(true),
        )
        val rows = widgetSettings(listOf("ldac"), snapshot)
        val changed = snapshot + ("wearingDetection" to Setting.ToggleSetting(false))
        assertEquals(rows, widgetSettings(listOf("ldac"), changed))

        val state: SettingWidgetState = SettingWidgetState.Modular("A3954", rows = rows)
        assertEquals(state, Json.decodeFromString<SettingWidgetState>(Json.encodeToString(state)))
    }
}
