package io.github.sckrat.openscl4.features.battery

import io.github.sckrat.openscl4.lib.wrapper.Setting
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class BatteryShapeTest {
    @Test
    fun the_system_percentage_is_only_used_where_it_helps() {
        val single = BatteryShape(isTws = false, scale = 5)
        val coarsePair = BatteryShape(isTws = true, scale = 5)
        val exactPair = BatteryShape(isTws = true, scale = 100)

        assertFalse(useSystemBattery(SystemBatteryMode.Off, single, 80))
        assertFalse(useSystemBattery(SystemBatteryMode.SingleBatteryOnly, single, null))
        assertTrue(useSystemBattery(SystemBatteryMode.SingleBatteryOnly, single, 80))
        assertFalse(useSystemBattery(SystemBatteryMode.SingleBatteryOnly, coarsePair, 80))
        assertTrue(useSystemBattery(SystemBatteryMode.Always, coarsePair, 80))
        // an exact pair would only lose detail: the system number is never used
        assertFalse(useSystemBattery(SystemBatteryMode.Always, exactPair, 100))
        assertFalse(systemBatteryApplies(exactPair))
        assertTrue(systemBatteryApplies(coarsePair))
        assertTrue(systemBatteryTwsApplies(coarsePair))
        assertFalse(systemBatteryTwsApplies(exactPair))
        assertFalse(systemBatteryTwsApplies(single))
    }

    @Test
    fun the_shape_reads_the_scale_from_the_raw_fraction_and_not_from_a_percentage() {
        // The modular catalog publishes the raw fraction as the value and the percentage as the shown
        // one, exactly as the legacy drivers do.
        val pair = listOf(
            "twsStatus" to Setting.InformationSetting("Connected", "Connected"),
        )
        val percentage = batteryShape(
            mapOf(
                "batteryLevelLeft" to Setting.InformationSetting("100%", "100%"),
            ) + pair,
        )
        assertTrue(percentage.isTws)
        assertNull("a bare percentage carries no scale", percentage.scale)

        val fraction = batteryShape(
            mapOf(
                "batteryLevelLeft" to Setting.InformationSetting("100/100", "100%"),
            ) + pair,
        )
        assertTrue(fraction.isTws)
        assertEquals(100, fraction.scale)
        assertFalse(
            "an exact pair must not offer the system percentage",
            systemBatteryApplies(fraction),
        )
        assertFalse(systemBatteryTwsApplies(fraction))
        assertFalse(useSystemBattery(SystemBatteryMode.Always, fraction, 100))
    }
}
