package io.github.sckrat.openscl4.ui.sound

import io.github.sckrat.openscl4.lib.bindings.clientPresetSummary
import io.github.sckrat.openscl4.lib.wrapper.Equalizer
import io.github.sckrat.openscl4.lib.wrapper.QuickPreset
import io.github.sckrat.openscl4.lib.wrapper.QuickPresetField
import io.github.sckrat.openscl4.lib.wrapper.Select
import io.github.sckrat.openscl4.lib.wrapper.Setting
import io.github.sckrat.openscl4.lib.wrapper.toValue
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SoundPresetsTest {
    private fun soundPresetStatus(
        preset: QuickPreset,
        settings: Map<String, Setting>,
        lastAppliedName: String? = null,
    ): SoundPresetStatus = SoundPresetStatus.valueOf(clientPresetSummary(preset, settings, lastAppliedName).status)

    @Test
    fun aLegacyPresetCardShowsTheFactoryProfileAndIgnoresTheCustomCurve() {
        val profile = QuickPresetField("presetEqualizerProfile", "Acoustic".toValue(), true)
        val curve = QuickPresetField("volumeAdjustments", listOf(1.toShort()).toValue(), true)
        val preset = QuickPreset("Legacy", listOf(curve, profile))
        val equalizer = Equalizer(listOf(100u.toUShort()), fractionDigits = 1, min = -120, max = 134)
        val factory = Setting.PresetEqualizerProfileSelect(
            equalizer,
            Select(listOf("Acoustic"), listOf("Acoustic")),
            listOf(listOf(0.toShort())),
            "Acoustic",
        )
        val settings = mapOf(
            "presetEqualizerProfile" to factory,
            "volumeAdjustments" to Setting.EqualizerSetting(equalizer, false, listOf(0.toShort())),
        )
        val summary = clientPresetSummary(preset, settings, preset.name)
        assertEquals("Applied", summary.status)
        assertEquals(listOf(profile), summary.fields)
        assertEquals(
            SoundPresetStatus.NotApplied,
            soundPresetStatus(preset, settings + ("presetEqualizerProfile" to factory.copy(value = null)), preset.name),
        )
    }

    @Test
    fun emptyPresetIsNotApplied() {
        assertEquals(SoundPresetStatus.NotApplied, soundPresetStatus(QuickPreset("Empty", emptyList()), emptyMap()))
    }

    @Test
    fun presetWithOnlyDisabledFieldsIsNotApplied() {
        val preset = QuickPreset("Disabled", listOf(QuickPresetField("wearingDetection", true.toValue(), false)))
        assertEquals(
            SoundPresetStatus.NotApplied,
            soundPresetStatus(preset, mapOf("wearingDetection" to Setting.ToggleSetting(true))),
        )
    }

    @Test
    fun enabledFieldMustBeAvailable() {
        val preset = QuickPreset("Missing", listOf(QuickPresetField("wearingDetection", true.toValue(), true)))
        assertEquals(SoundPresetStatus.NotApplied, soundPresetStatus(preset, emptyMap()))
    }

    @Test
    fun enabledFieldMustMatchCurrentDeviceValue() {
        val preset = QuickPreset("Different", listOf(QuickPresetField("wearingDetection", true.toValue(), true)))
        assertEquals(
            SoundPresetStatus.NotApplied,
            soundPresetStatus(preset, mapOf("wearingDetection" to Setting.ToggleSetting(false))),
        )
    }

    @Test
    fun matchingEnabledFieldIsApplied() {
        val preset = QuickPreset("Matching", listOf(QuickPresetField("wearingDetection", true.toValue(), true)))
        assertEquals(
            SoundPresetStatus.MatchesCurrent,
            soundPresetStatus(preset, mapOf("wearingDetection" to Setting.ToggleSetting(true))),
        )
    }

    @Test
    fun disabledMismatchDoesNotInvalidateAppliedPreset() {
        val preset = QuickPreset(
            "Partial",
            listOf(
                QuickPresetField("wearingDetection", true.toValue(), true),
                QuickPresetField("limitHighVolume", false.toValue(), false),
            ),
        )
        val settings = mapOf(
            "wearingDetection" to Setting.ToggleSetting(true),
            "limitHighVolume" to Setting.ToggleSetting(true),
        )
        assertEquals(SoundPresetStatus.MatchesCurrent, soundPresetStatus(preset, settings))
    }

    @Test
    fun allEnabledFieldsMustMatch() {
        val preset = QuickPreset(
            "Multiple",
            listOf(
                QuickPresetField("wearingDetection", true.toValue(), true),
                QuickPresetField("limitHighVolume", true.toValue(), true),
            ),
        )
        val settings = mapOf(
            "wearingDetection" to Setting.ToggleSetting(true),
            "limitHighVolume" to Setting.ToggleSetting(false),
        )
        assertEquals(SoundPresetStatus.NotApplied, soundPresetStatus(preset, settings))
    }

    @Test
    fun duplicateCategoryFieldsProduceOneEditorAndSummaryEntry() {
        val spatial = QuickPresetField("spatialAudio", true.toValue(), true)
        val volume = QuickPresetField("limitHighVolume", false.toValue(), true)
        val preset = QuickPreset("Shared categories", listOf(spatial, volume, spatial))

        val fields = soundPresetFields(preset)

        assertEquals(listOf(spatial, volume), fields)
        assertEquals(fields.size, fields.map { it.settingId }.distinct().size)
        assertEquals(2, fields.count { it.isEnabled })
    }

    @Test
    fun lastEnabledDuplicateMatchesTheFinalNativeActivationValue() {
        val first = QuickPresetField("spatialAudio", true.toValue(), true)
        val last = QuickPresetField("spatialAudio", false.toValue(), true)
        val preset = QuickPreset("Ordered values", listOf(first, last))

        assertEquals(listOf(last), soundPresetFields(preset))
        assertEquals(
            SoundPresetStatus.MatchesCurrent,
            soundPresetStatus(preset, mapOf("spatialAudio" to Setting.ToggleSetting(false))),
        )
        assertEquals(
            SoundPresetStatus.NotApplied,
            soundPresetStatus(preset, mapOf("spatialAudio" to Setting.ToggleSetting(true))),
        )
    }

    @Test
    fun disabledDuplicateDoesNotOverrideAnEnabledOccurrence() {
        val enabled = QuickPresetField("spatialAudio", true.toValue(), true)
        val disabled = QuickPresetField("spatialAudio", false.toValue(), false)
        val preset = QuickPreset("Mixed flags", listOf(enabled, disabled))

        assertEquals(listOf(enabled), soundPresetFields(preset))
        assertEquals(
            SoundPresetStatus.MatchesCurrent,
            soundPresetStatus(preset, mapOf("spatialAudio" to Setting.ToggleSetting(true))),
        )
    }

    @Test
    fun duplicatesWithNoEnabledOccurrenceRemainDisabled() {
        val first = QuickPresetField("spatialAudio", true.toValue(), false)
        val last = QuickPresetField("spatialAudio", false.toValue(), false)
        val preset = QuickPreset("Disabled duplicates", listOf(first, last))

        assertEquals(listOf(last), soundPresetFields(preset))
        assertEquals(
            SoundPresetStatus.NotApplied,
            soundPresetStatus(preset, mapOf("spatialAudio" to Setting.ToggleSetting(false))),
        )
    }

    // Two presets that enable different settings can both match the device at the same time
    private val anc = QuickPreset("ANC", listOf(QuickPresetField("wearingDetection", true.toValue(), true)))
    private val equalizer = QuickPreset("Equalizer", listOf(QuickPresetField("limitHighVolume", false.toValue(), true)))
    private val deviceMatchingBoth = mapOf(
        "wearingDetection" to Setting.ToggleSetting(true),
        "limitHighVolume" to Setting.ToggleSetting(false),
    )

    @Test
    fun onlyTheLastAppliedPresetIsAppliedWhenSeveralMatch() {
        assertEquals(SoundPresetStatus.Applied, soundPresetStatus(anc, deviceMatchingBoth, "ANC"))
        assertEquals(SoundPresetStatus.MatchesCurrent, soundPresetStatus(equalizer, deviceMatchingBoth, "ANC"))
    }

    @Test
    fun matchingPresetIsNotAppliedWhenNothingWasApplied() {
        assertEquals(SoundPresetStatus.MatchesCurrent, soundPresetStatus(anc, deviceMatchingBoth, null))
        assertEquals(SoundPresetStatus.MatchesCurrent, soundPresetStatus(equalizer, deviceMatchingBoth, null))
    }

    @Test
    fun lastAppliedPresetStopsBeingAppliedWhenOneOfItsSettingsChanges() {
        val changed = deviceMatchingBoth + ("wearingDetection" to Setting.ToggleSetting(false))
        assertEquals(SoundPresetStatus.NotApplied, soundPresetStatus(anc, changed, "ANC"))
        assertEquals(SoundPresetStatus.MatchesCurrent, soundPresetStatus(equalizer, changed, "ANC"))
    }

    @Test
    fun changingASettingThePresetDoesNotUseKeepsItApplied() {
        val changed = deviceMatchingBoth + ("limitHighVolume" to Setting.ToggleSetting(true))
        assertEquals(SoundPresetStatus.Applied, soundPresetStatus(anc, changed, "ANC"))
    }

    @Test
    fun presetWithoutEnabledFieldsIsNeverApplied() {
        val empty = QuickPreset("Empty", listOf(QuickPresetField("wearingDetection", true.toValue(), false)))
        assertEquals(SoundPresetStatus.NotApplied, soundPresetStatus(empty, deviceMatchingBoth, "Empty"))
    }

    @Test
    fun presetsWithBlockedFieldsAreReported() {
        val equalizerPreset = QuickPreset(
            "Bass",
            listOf(QuickPresetField("presetEqualizerProfile", "BassBooster".toValue(), true)),
        )
        val disabledEqualizer = QuickPreset(
            "Off",
            listOf(QuickPresetField("volumeAdjustments", "x".toValue(), false)),
        )
        val oneEarbud = mapOf(
            "twsStatus" to Setting.InformationSetting("Disconnected", "Disconnected"),
        )
        assertTrue(presetsUseBlockedSettings(listOf(anc, equalizerPreset), oneEarbud))
        assertFalse(presetsUseBlockedSettings(listOf(anc, disabledEqualizer), oneEarbud))
        assertFalse(presetsUseBlockedSettings(emptyList(), oneEarbud))
        assertFalse(presetsUseBlockedSettings(listOf(equalizerPreset), emptyMap()))
    }
}
