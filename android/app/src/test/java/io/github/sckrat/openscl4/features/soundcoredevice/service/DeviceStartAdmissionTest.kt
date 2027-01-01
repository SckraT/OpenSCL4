package io.github.sckrat.openscl4.features.soundcoredevice.service

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class DeviceStartAdmissionTest {
    @Test
    fun legacyAndPreviousProcessStartsAreRefused() {
        assertFalse(admitDeviceStart(null, null, null, "current", 0L, true))
        assertFalse(admitDeviceStart("old", DeviceStartSource.WIDGET, 0L, "current", 0L, true))
        assertFalse(admitDeviceStart("current", null, null, "current", 0L, true))
    }

    @Test
    fun widgetStartsBelongToAnExactDisconnectedProjection() {
        assertTrue(admitDeviceStart("current", DeviceStartSource.WIDGET, 0L, "current", 0L, true))
        assertTrue(admitDeviceStart("current", DeviceStartSource.WIDGET, 9L, "current", 9L, true))
        assertFalse(admitDeviceStart("current", DeviceStartSource.WIDGET, 8L, "current", 9L, true))
        assertFalse(admitDeviceStart("current", DeviceStartSource.WIDGET, 9L, "current", 9L, false))
        assertFalse(admitDeviceStart("current", DeviceStartSource.WIDGET, null, "current", 9L, true))
    }

    @Test
    fun currentAppAndAutoConnectStartsKeepTheirOwnAdmissionRules() {
        assertTrue(admitDeviceStart("current", DeviceStartSource.APP, null, "current", 9L, false))
        assertTrue(admitDeviceStart("current", DeviceStartSource.AUTO_CONNECT, null, "current", 9L, false))
        assertFalse(admitDeviceStart("current", DeviceStartSource.APP, 9L, "current", 9L, true))
    }
}
