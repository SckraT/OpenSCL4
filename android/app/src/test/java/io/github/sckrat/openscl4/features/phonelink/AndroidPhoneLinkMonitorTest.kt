package io.github.sckrat.openscl4.features.phonelink

import android.Manifest
import android.app.Application
import android.bluetooth.BluetoothA2dp
import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothHeadset
import android.bluetooth.BluetoothManager
import android.bluetooth.BluetoothProfile
import android.content.Intent
import android.os.Looper
import androidx.test.core.app.ApplicationProvider
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [33], application = Application::class)
class AndroidPhoneLinkMonitorTest {
    private lateinit var application: Application
    private lateinit var monitor: AndroidPhoneLinkMonitor
    private lateinit var device: BluetoothDevice

    @Before
    fun startMonitor() {
        application = ApplicationProvider.getApplicationContext<Application>()
        shadowOf(application).grantPermissions(Manifest.permission.BLUETOOTH_CONNECT)
        val adapter = application.getSystemService(BluetoothManager::class.java).adapter
        shadowOf(adapter).setState(BluetoothAdapter.STATE_ON)
        device = adapter.getRemoteDevice("02:00:00:00:00:01")
        monitor = AndroidPhoneLinkMonitor(application)
        monitor.start()
    }

    @After
    fun stopMonitor() {
        monitor.stop()
    }

    @Test
    fun lastAudioDisconnectBlocksControlWhileAclAndTheAppSessionRemainConnected() {
        val a2dp = BluetoothA2dp.ACTION_CONNECTION_STATE_CHANGED
        val headset = BluetoothHeadset.ACTION_CONNECTION_STATE_CHANGED
        val connected = BluetoothProfile.STATE_CONNECTED
        val disconnected = BluetoothProfile.STATE_DISCONNECTED
        send(BluetoothDevice.ACTION_ACL_CONNECTED)
        send(a2dp, connected, disconnected)
        send(headset, connected, disconnected)
        assertEquals(BluetoothAccess.Ready, monitor.snapshot.value.access)
        assertEquals(setOf(device.address.lowercase()), monitor.snapshot.value.aclAddresses)
        assertFalse(controlIsBlocked())

        send(a2dp, disconnected, connected)
        assertFalse(controlIsBlocked())

        send(headset, disconnected, connected)
        assertTrue(
            "the last audio profile explicitly disconnected while ACL and the app session remained connected",
            controlIsBlocked(),
        )
    }

    @Test
    fun terminalA2dpEventCanConfirmLossWithoutAnInitialConnectedEventOrAcl() =
        verifyAudioTransitions(BluetoothA2dp.ACTION_CONNECTION_STATE_CHANGED)

    @Test
    fun terminalHeadsetEventCanConfirmLossWithoutAnInitialConnectedEventOrAcl() =
        verifyAudioTransitions(BluetoothHeadset.ACTION_CONNECTION_STATE_CHANGED)

    private fun verifyAudioTransitions(action: String) {
        val connected = BluetoothProfile.STATE_CONNECTED
        val disconnected = BluetoothProfile.STATE_DISCONNECTED
        val connecting = BluetoothProfile.STATE_CONNECTING
        val disconnecting = BluetoothProfile.STATE_DISCONNECTING
        send(action, connecting, disconnected)
        send(action, disconnected, connecting)
        assertFalse(controlIsBlocked())

        send(action, disconnecting, connected)
        assertFalse(controlIsBlocked())
        send(action, BluetoothAdapter.ERROR, connected)
        assertFalse(controlIsBlocked())

        send(action, disconnected, disconnecting)
        assertTrue(controlIsBlocked())
        assertEquals(emptySet<String>(), monitor.snapshot.value.aclAddresses)

        send(action, connecting, disconnected)
        assertTrue(controlIsBlocked())
        send(action, connected, connecting)
        assertFalse(controlIsBlocked())
    }

    private fun controlIsBlocked(): Boolean =
        phoneLinkBlocksControl(monitor.snapshot.value, device.address, liveSession = true)

    private fun send(action: String, state: Int? = null, previousState: Int? = null) {
        val intent = Intent(action).putExtra(BluetoothDevice.EXTRA_DEVICE, device)
        state?.let { intent.putExtra(BluetoothProfile.EXTRA_STATE, it) }
        previousState?.let { intent.putExtra(BluetoothProfile.EXTRA_PREVIOUS_STATE, it) }
        application.sendBroadcast(intent)
        shadowOf(Looper.getMainLooper()).idle()
    }
}
