package io.github.sckrat.openscl4.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test

/** Device addresses never identify a device in a log line or diagnostic message (#138, #261). */
class RedactedMacTest {
    @Test
    fun aDeviceAddressIsOnlyEverLoggedRedacted() {
        val address = "AA:BB:CC:DD:EE:FF"
        val line = "auto connecting to ${redactedMacAddress(address)}"

        assertEquals("<redacted-mac>", redactedMacAddress(address))
        assertFalse(line.contains(address, ignoreCase = true))
        assertFalse(line.contains("AA:BB", ignoreCase = true))
        assertFalse(line.contains("EE:FF", ignoreCase = true))
    }
}
