package com.oppzippy.openscq30.features.modular

import com.oppzippy.openscq30.lib.bindings.AvailabilityReason
import com.oppzippy.openscq30.lib.bindings.ClientSettingAvailability
import com.oppzippy.openscq30.lib.bindings.ClientSettingControl
import com.oppzippy.openscq30.lib.wrapper.Equalizer
import com.oppzippy.openscq30.lib.wrapper.Range
import com.oppzippy.openscq30.lib.wrapper.Select
import com.oppzippy.openscq30.lib.wrapper.Setting
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The standard screen renders the catalog of the confirmed revision, not a Kotlin copy of the model.
 *
 * The fixtures deliberately carry different abbreviated catalogs for an A3062 and an A3949: the mapper can
 * only group, type and expose the rows it is handed, so a model cannot gain another model's settings in the
 * UI. The A3062 mode fixture mirrors the values of the virtual `open_with` probe. The A3949 fixture keeps
 * representative rows and an expected settings list; the exhaustive 20-row catalog and availability claim
 * belongs to the Rust `catalog_tests`, not to this hand-built snapshot.
 */
class ModularDeviceSettingsContentTest {
    @Test
    fun a3062SubmodesComeFromItsCatalogWithTheSharedControlsAndReasons() {
        val catalog = listOf(
            entry(
                "ambientSoundMode",
                "soundModes",
                ModularPilotSettingKind.CONTROL,
                select("Normal", "NoiseCanceling", "Transparency", "Normal"),
            ),
            entry(
                "noiseCancelingMode",
                "soundModes",
                ModularPilotSettingKind.CONTROL,
                select("Adaptive", "Custom", "Adaptive"),
            ),
            entry(
                "manualNoiseCanceling",
                "soundModes",
                ModularPilotSettingKind.CONTROL,
                Setting.I32RangeSetting(Range(1, 5, 1), 5),
            ),
            entry(
                "manualTransparency",
                "soundModes",
                ModularPilotSettingKind.CONTROL,
                Setting.I32RangeSetting(Range(1, 5, 1), 5),
            ),
            entry(
                "windNoiseSuppression",
                "soundModes",
                ModularPilotSettingKind.CONTROL,
                Setting.ToggleSetting(false),
            ),
            entry(
                "firmwareVersion",
                "deviceInformation",
                ModularPilotSettingKind.INFORMATION,
                Setting.InformationSetting("01.20", "01.20"),
            ),
            entry(
                "importCustomEqualizerProfiles",
                "equalizerImportExport",
                ModularPilotSettingKind.ACTION,
                Setting.ImportStringSetting(confirmationMessage = null),
            ),
            entry(
                "limitHighVolume",
                "limitHighVolume",
                ModularPilotSettingKind.CONTROL,
                Setting.ToggleSetting(false),
            ),
            entry(
                "limitHighVolumeDbLimit",
                "limitHighVolume",
                ModularPilotSettingKind.CONTROL,
                Setting.I32RangeSetting(Range(60, 100, 1), 85),
            ),
        )
        val snapshot = snapshot(model = "A3062", firmware = "01.20", catalog = catalog)

        val content = snapshot.toDeviceSettingsContent()

        assertEquals("SoundcoreA3062", content.deviceModel)
        assertEquals("01.20", content.firmware)
        assertEquals(
            listOf(
                "ambientSoundMode",
                "noiseCancelingMode",
                "manualNoiseCanceling",
                "manualTransparency",
                "windNoiseSuppression",
            ),
            content.byCategory.getValue("soundModes").map { it.first },
        )
        assertEquals(
            listOf("limitHighVolume", "limitHighVolumeDbLimit"),
            content.byCategory.getValue("limitHighVolume").map { it.first },
        )
        assertEquals(
            ClientSettingAvailability.Available,
            content.availability.getValue("noiseCancelingMode"),
        )
        // Shared presentation disables the dependent limit while its parent toggle is off.
        assertEquals(ClientSettingControl.DISABLED, content.controls["limitHighVolumeDbLimit"])
        assertNull(content.controls["limitHighVolume"])
        assertNull(content.controls["noiseCancelingMode"])
        assertEquals(
            listOf(
                "ambientSoundMode",
                "noiseCancelingMode",
                "manualNoiseCanceling",
                "manualTransparency",
                "windNoiseSuppression",
                "firmwareVersion",
                "limitHighVolume",
                "limitHighVolumeDbLimit",
            ),
            content.settings.map { it.first },
        )
        assertNull(content.availability["importCustomEqualizerProfiles"])
        assertEquals(
            "the local profile action is exposed to the dedicated profiles page",
            listOf("importCustomEqualizerProfiles"),
            content.localProfileEntries.map { it.settingId },
        )
        // The A3954's mode-only and button ids are absent from this model's catalog.
        assertFalse(content.availability.containsKey("soundMode"))
        assertFalse(content.availability.containsKey("leftSinglePress"))
    }

    @Test
    fun a3949KeepsItsReadOnlyCurveAndHasNoForeignModeOrLdacRows() {
        val catalog = listOf(
            entry(
                "volumeAdjustments",
                "equalizer",
                ModularPilotSettingKind.CONTROL,
                Setting.EqualizerSetting(
                    setting = Equalizer(listOf(100u, 200u), fractionDigits = 1, min = -6, max = 6),
                    readOnly = true,
                    value = listOf(0, 0),
                ),
                availability = ModularPilotAvailability.ReadOnly(
                    ModularPilotAvailabilityReason.MODEL_WITHOUT_WRITE,
                ),
            ),
            entry(
                "presetEqualizerProfile",
                "equalizer",
                ModularPilotSettingKind.CONTROL,
                Setting.PresetEqualizerProfileSelect(
                    equalizer = Equalizer(emptyList(), 1, -6, 6),
                    select = Select(listOf("Balanced"), listOf("Balanced")),
                    presets = listOf(listOf(0, 0)),
                    value = "Balanced",
                ),
            ),
            entry(
                "gamingMode",
                "soundModes",
                ModularPilotSettingKind.CONTROL,
                Setting.ToggleSetting(false),
            ),
            entry(
                "firmwareVersionLeft",
                "deviceInformation",
                ModularPilotSettingKind.INFORMATION,
                Setting.InformationSetting("01.20", "01.20"),
            ),
            entry(
                "importCustomEqualizerProfiles",
                "equalizerImportExport",
                ModularPilotSettingKind.ACTION,
                Setting.ImportStringSetting(confirmationMessage = null),
            ),
        )
        val snapshot = snapshot(model = "A3949", firmware = "01.20", catalog = catalog)

        val content = snapshot.toDeviceSettingsContent()

        assertEquals("SoundcoreA3949", content.deviceModel)
        assertEquals(setOf("equalizer", "soundModes", "deviceInformation"), content.byCategory.keys)
        assertEquals(
            ClientSettingAvailability.ReadOnly(AvailabilityReason.MODEL_WITHOUT_WRITE),
            content.availability.getValue("volumeAdjustments"),
        )
        assertNull(content.availability["ambientSoundMode"])
        assertNull(content.availability["noiseCancelingMode"])
        assertNull(content.availability["manualNoiseCanceling"])
        assertNull(content.availability["ldac"])
        assertNull(content.availability["leftSinglePress"])
        // Local profile actions stay out of the generic setting lists and reach the dedicated page.
        assertNull(content.availability["importCustomEqualizerProfiles"])
        assertEquals(
            "the local profile action is exposed to the dedicated profiles page",
            listOf("importCustomEqualizerProfiles"),
            content.localProfileEntries.map { it.settingId },
        )
        assertEquals(
            listOf("volumeAdjustments", "presetEqualizerProfile", "gamingMode", "firmwareVersionLeft"),
            content.settings.map { it.first },
        )
    }

    @Test
    fun d1301SleepAndAlarmRowsKeepTheirTypesCategoriesAndBounds() {
        val days = listOf("Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday")
        val catalog = listOf(
            entry(
                "autoSwitchOnceAsleep",
                "miscellaneous",
                ModularPilotSettingKind.CONTROL,
                Setting.SelectSetting(
                    Select(
                        listOf("KeepAudio", "PauseAudio", "PlayLocalAudio"),
                        listOf("Keep audio", "Pause audio", "Play local audio"),
                    ),
                    "PauseAudio",
                ),
            ),
            entry(
                "autoStopTimer",
                "miscellaneous",
                ModularPilotSettingKind.CONTROL,
                Setting.ToggleSetting(false),
            ),
            entry(
                "autoStopTimerDuration",
                "miscellaneous",
                ModularPilotSettingKind.CONTROL,
                Setting.I32RangeSetting(Range(1, 240, 1), 30),
            ),
            entry(
                "createAlarm",
                "alarms",
                ModularPilotSettingKind.ACTION,
                Setting.Action(),
            ),
            entry(
                "alarm1Enabled",
                "alarms",
                ModularPilotSettingKind.CONTROL,
                Setting.ToggleSetting(false),
            ),
            entry(
                "alarm1Time",
                "alarms",
                ModularPilotSettingKind.CONTROL,
                Setting.TimeOfDay(450),
            ),
            entry(
                "alarm1Repeat",
                "alarms",
                ModularPilotSettingKind.CONTROL,
                Setting.MultiSelectSetting(Select(days, days), listOf("Monday", "Friday")),
            ),
            entry(
                "alarm1WakeUpTune",
                "alarms",
                ModularPilotSettingKind.CONTROL,
                Setting.SelectSetting(
                    Select(listOf("Nature", "Glow", "Rhythm", "Bloom"), listOf("Nature", "Glow", "Rhythm", "Bloom")),
                    "Glow",
                ),
            ),
            entry(
                "alarm1Volume",
                "alarms",
                ModularPilotSettingKind.CONTROL,
                Setting.I32RangeSetting(Range(0, 100, 1), 65),
            ),
            entry(
                "alarm1SnoozeDuration",
                "alarms",
                ModularPilotSettingKind.CONTROL,
                Setting.I32RangeSetting(Range(0, 10, 1), 7),
            ),
        )
        val snapshot = snapshot(model = "D1301", firmware = "01.91", catalog = catalog)

        val content = snapshot.toDeviceSettingsContent()

        assertEquals("SoundcoreD1301", content.deviceModel)
        assertEquals(setOf("miscellaneous", "alarms"), content.byCategory.keys)
        assertEquals(
            listOf("autoSwitchOnceAsleep", "autoStopTimer", "autoStopTimerDuration"),
            content.byCategory.getValue("miscellaneous").map { it.first },
        )
        assertEquals(
            listOf(
                "createAlarm",
                "alarm1Enabled",
                "alarm1Time",
                "alarm1Repeat",
                "alarm1WakeUpTune",
                "alarm1Volume",
                "alarm1SnoozeDuration",
            ),
            content.byCategory.getValue("alarms").map { it.first },
        )
        assertEquals(
            Setting.TimeOfDay(450),
            content.byCategory.getValue("alarms").single { it.first == "alarm1Time" }.second,
        )
        val repeat = content.byCategory.getValue("alarms")
            .single { it.first == "alarm1Repeat" }.second as Setting.MultiSelectSetting
        assertEquals(listOf("Monday", "Friday"), repeat.values)
        assertEquals(days, repeat.setting.options)
        val duration = content.settings.single { it.first == "autoStopTimerDuration" }.second
            as Setting.I32RangeSetting
        assertEquals(Range(1, 240, 1), duration.setting)
        assertEquals(30, duration.value)
        val volume = content.settings.single { it.first == "alarm1Volume" }.second
            as Setting.I32RangeSetting
        assertEquals(Range(0, 100, 1), volume.setting)
        assertEquals(65, volume.value)
        val snooze = content.settings.single { it.first == "alarm1SnoozeDuration" }.second
            as Setting.I32RangeSetting
        assertEquals(Range(0, 10, 1), snooze.setting)
        assertEquals(7, snooze.value)
        assertTrue(content.settings.single { it.first == "createAlarm" }.second is Setting.Action)
        assertEquals(
            ClientSettingAvailability.Available,
            content.availability.getValue("autoStopTimerDuration"),
        )
        // The D1301 catalog neither borrows foreign model rows nor exposes
        // personal identifiers that the shared rule reserves.
        assertNull(content.availability["noiseCancelingMode"])
        assertNull(content.availability["ldac"])
        assertNull(content.availability["serialNumber"])
        assertNull(content.availability["alarm2Time"])
        // Local profile actions stay with #426 and are not part of this model.
        assertNull(content.availability["importCustomEqualizerProfiles"])
    }

    @Test
    fun sharedAvailabilityReasonsMapBackWithoutLosingTheReason() {
        assertEquals(
            ClientSettingAvailability.Available,
            ModularPilotAvailability.Available.toClientSettingAvailability(),
        )
        assertEquals(
            ClientSettingAvailability.ReadOnly(AvailabilityReason.REQUIRES_BOTH_EARBUDS),
            ModularPilotAvailability.ReadOnly(
                ModularPilotAvailabilityReason.REQUIRES_BOTH_EARBUDS,
            ).toClientSettingAvailability(),
        )
        assertEquals(
            ClientSettingAvailability.Unavailable(AvailabilityReason.NO_READ_BACK),
            ModularPilotAvailability.Unavailable(
                ModularPilotAvailabilityReason.NO_READ_BACK,
            ).toClientSettingAvailability(),
        )
        assertEquals(
            ClientSettingAvailability.Unavailable(AvailabilityReason.MODEL_WITHOUT_WRITE),
            ModularPilotAvailability.Unavailable(
                ModularPilotAvailabilityReason.MODEL_WITHOUT_WRITE,
            ).toClientSettingAvailability(),
        )
        assertEquals(
            ClientSettingAvailability.Unavailable(AvailabilityReason.NO_DEVICE_STATE),
            ModularPilotAvailability.Unavailable(
                ModularPilotAvailabilityReason.NO_DEVICE_STATE,
            ).toClientSettingAvailability(),
        )
    }

    @Test
    fun sourcesStayOpaqueListDataAndNeverBecomeCatalogRows() {
        val peers = listOf(
            ModularPilotPeer(id = 11L, connected = true),
            ModularPilotPeer(id = 12L, connected = false),
        )
        val content = snapshot(
            model = "A3062",
            firmware = "01.20",
            catalog = emptyList(),
            peers = peers,
        ).toDeviceSettingsContent()

        assertEquals(peers, content.peers)
        assertTrue(content.settings.isEmpty())
        assertTrue(content.byCategory.isEmpty())
        assertNull(content.availability["dualConnectionsDevices"])

        val withoutList = snapshot(model = "A3062", firmware = "01.20", catalog = emptyList()).toDeviceSettingsContent()
        assertNull(withoutList.peers)
    }

    @Test
    fun a3954SpatialControlsComeFromTheSharedPresentationRules() {
        val spatialOff = snapshot(
            model = "A3954",
            firmware = "04.29",
            catalog = listOf(
                entry("spatialAudio", "miscellaneous", ModularPilotSettingKind.CONTROL, Setting.ToggleSetting(false)),
                entry(
                    "spatialAudioMode",
                    "miscellaneous",
                    ModularPilotSettingKind.CONTROL,
                    select("Music", "Music", "Podcast", "Movie", "Gaming"),
                ),
                entry(
                    "spatialAudioMusicMode",
                    "miscellaneous",
                    ModularPilotSettingKind.CONTROL,
                    select("Fixed", "Fixed", "HeadTracking"),
                ),
            ),
        ).toDeviceSettingsContent()
        assertEquals(ClientSettingControl.DISABLED, spatialOff.controls["spatialAudioMode"])
        assertEquals(ClientSettingControl.DISABLED, spatialOff.controls["spatialAudioMusicMode"])

        val spatialOnNonMusic = snapshot(
            model = "A3954",
            firmware = "04.29",
            catalog = listOf(
                entry("spatialAudio", "miscellaneous", ModularPilotSettingKind.CONTROL, Setting.ToggleSetting(true)),
                entry(
                    "spatialAudioMode",
                    "miscellaneous",
                    ModularPilotSettingKind.CONTROL,
                    select("Podcast", "Music", "Podcast", "Movie", "Gaming"),
                ),
                entry(
                    "spatialAudioMusicMode",
                    "miscellaneous",
                    ModularPilotSettingKind.CONTROL,
                    select("Fixed", "Fixed", "HeadTracking"),
                ),
            ),
        ).toDeviceSettingsContent()
        assertNull(spatialOnNonMusic.controls["spatialAudioMode"])
        assertEquals(ClientSettingControl.HIDDEN, spatialOnNonMusic.controls["spatialAudioMusicMode"])
    }

    @Test
    fun aDeviceModelCodeAndAnAlreadyPrefixedModelNameBothTranslateToTheLegacyKey() {
        assertEquals("SoundcoreA3954", legacyDeviceModelKey("A3954"))
        assertEquals("SoundcoreA3954", legacyDeviceModelKey("SoundcoreA3954"))
        assertEquals("SoundcoreD1202C", legacyDeviceModelKey("D1202C"))
        assertTrue(legacyDeviceModelKey("A3954").startsWith("Soundcore"))
    }

    private fun select(current: String, vararg options: String): Setting.SelectSetting {
        val values = options.toList()
        return Setting.SelectSetting(Select(values, values), current)
    }

    private fun entry(
        settingId: String,
        category: String,
        kind: ModularPilotSettingKind,
        setting: Setting,
        availability: ModularPilotAvailability = ModularPilotAvailability.Available,
    ) = ModularPilotCatalogEntry(
        settingId = settingId,
        category = category,
        kind = kind,
        setting = setting,
        availability = availability,
    )

    private fun snapshot(
        model: String,
        firmware: String?,
        catalog: List<ModularPilotCatalogEntry>,
        peers: List<ModularPilotPeer>? = null,
    ) = ModularPilotSnapshot(
        model = model,
        firmware = firmware,
        battery = ModularPilotBattery(device = 80, left = null, right = null, case = null),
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
}
