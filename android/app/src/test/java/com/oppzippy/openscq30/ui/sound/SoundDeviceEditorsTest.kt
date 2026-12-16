package com.oppzippy.openscq30.ui.sound

import com.oppzippy.openscq30.lib.bindings.ControlSide
import com.oppzippy.openscq30.lib.wrapper.Range
import com.oppzippy.openscq30.lib.wrapper.Select
import com.oppzippy.openscq30.lib.wrapper.Setting
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SoundDeviceEditorsTest {
    @Test
    fun safeVolumeSendsOnlySupportedSteps() {
        val range = Range(start = 75, end = 100, step = 5)
        assertEquals(75, snapSoundRangeValue(range, 75f))
        assertEquals(85, snapSoundRangeValue(range, 83f))
        assertEquals(90, snapSoundRangeValue(range, 92f))
        assertEquals(100, snapSoundRangeValue(range, 100f))
    }

    @Test
    fun rangesQuantizeRelativeToTheirStart() {
        val range = Range(start = 3, end = 15, step = 4)
        assertEquals(3, snapSoundRangeValue(range, -10f))
        assertEquals(7, snapSoundRangeValue(range, 8f))
        assertEquals(15, snapSoundRangeValue(range, 100f))
    }

    @Test
    fun unknownSelectionKeepsItsActualValue() {
        val select = Select(options = listOf("Music", "Movie"), localizedOptions = listOf("Музыка", "Фильмы"))
        assertEquals("Музыка", select.localizedOption("Music"))
        assertEquals("NewBackendMode", select.localizedOption("NewBackendMode"))
        assertNull(select.localizedOption(null))
    }

    @Test
    fun absentLocalizedLabelsUseBackendOptions() {
        val select = Select(options = listOf("English", "Japanese"), localizedOptions = listOf("English"))
        assertEquals("Japanese", select.localizedOption("Japanese"))
    }

    @Test
    fun sideTabsIncludeCallGesturesAndExcludeOtherCapabilities() {
        assertTrue(isSideControl("leftSlideUp", ControlSide.LEFT))
        assertTrue(isSideControl("rightLongPressDuringCall", ControlSide.RIGHT))
        assertFalse(isSideControl("rightSlideUp", ControlSide.LEFT))
        assertFalse(isSideControl("batteryLevelLeft", ControlSide.LEFT))
        assertFalse(isSideControl("leftFutureFeature", ControlSide.LEFT))
    }

    @Test
    fun allowedControlSidesRequireTheConfirmedTwsAndHost() {
        fun info(value: String) = Setting.InformationSetting(value, value)

        assertNull(
            "a model without the TWS information row keeps both sides",
            allowedControlSides(mapOf("hostDevice" to info("Right"))),
        )
        assertNull(
            "both connected earbuds admit both sides",
            allowedControlSides(mapOf("twsStatus" to info("Connected"), "hostDevice" to info("Right"))),
        )
        assertEquals(
            setOf(ControlSide.RIGHT),
            allowedControlSides(mapOf("twsStatus" to info("Disconnected"), "hostDevice" to info("Right"))),
        )
        assertEquals(
            setOf(ControlSide.LEFT),
            allowedControlSides(mapOf("twsStatus" to info("Disconnected"), "hostDevice" to info("Left"))),
        )
        assertTrue(
            "one earbud without a host cannot activate either side",
            allowedControlSides(mapOf("twsStatus" to info("Disconnected"))).orEmpty().isEmpty(),
        )
        assertTrue(
            "an unknown host cannot activate either side",
            allowedControlSides(
                mapOf("twsStatus" to info("Disconnected"), "hostDevice" to info("Unknown")),
            ).orEmpty().isEmpty(),
        )
        assertTrue(
            "an unknown TWS byte cannot activate either side",
            allowedControlSides(mapOf("twsStatus" to info("Unknown"))).orEmpty().isEmpty(),
        )
    }
}
