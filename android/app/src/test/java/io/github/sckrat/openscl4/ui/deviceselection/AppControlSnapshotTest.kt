package io.github.sckrat.openscl4.ui.deviceselection

import org.junit.Assert.assertEquals
import org.junit.Test

class AppControlSnapshotTest {
    private val mac = "AA:BB:CC:DD:EE:FF"

    @Test
    fun aConnectedActiveDeviceMapsToControlling() {
        assertEquals(
            AppControlSnapshot(mac, AppControl.Controlling),
            ActiveDevice(mac, ActiveDeviceState.Connected).toAppControlSnapshot(),
        )
    }

    @Test
    fun aConnectingActiveDeviceMapsToConnecting() {
        assertEquals(
            AppControlSnapshot(mac, AppControl.Connecting),
            ActiveDevice(mac, ActiveDeviceState.Connecting).toAppControlSnapshot(),
        )
    }

    @Test
    fun noActiveDeviceMeansNoControl() {
        assertEquals(AppControlSnapshot(), null.toAppControlSnapshot())
    }

    @Test
    fun onlyTheControlledDeviceKeepsItsPhase() {
        val snapshot = AppControlSnapshot("AA:BB:CC:DD:EE:FF", AppControl.Controlling)

        assertEquals(AppControl.Controlling, snapshot.phaseOf("aa:bb:cc:dd:ee:ff"))
        assertEquals(AppControl.NotControlling, snapshot.phaseOf("11:22:33:44:55:66"))
    }
}
