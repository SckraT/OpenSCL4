package io.github.sckrat.openscl4.features.phonelink

import android.Manifest
import android.annotation.SuppressLint
import android.bluetooth.BluetoothA2dp
import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothHeadset
import android.bluetooth.BluetoothManager
import android.bluetooth.BluetoothProfile
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.os.BadParcelableException
import android.os.Build
import androidx.core.content.ContextCompat
import androidx.core.content.IntentCompat
import dagger.hilt.android.qualifiers.ApplicationContext
import io.github.sckrat.openscl4.android.AndroidBluetoothProfiles
import io.github.sckrat.openscl4.android.BluetoothProfileDevices
import javax.inject.Inject
import javax.inject.Singleton
import kotlinx.coroutines.flow.StateFlow

@Singleton
class AndroidPhoneLinkMonitor @Inject constructor(@ApplicationContext private val context: Context) :
    PhoneLinkMonitor {
    private val bluetoothManager: BluetoothManager? = context.getSystemService(BluetoothManager::class.java)
    private val core = PhoneLinkMonitorCore()

    private val profileDevices = BluetoothProfileDevices(
        bluetooth = AndroidBluetoothProfiles(context),
        onProfileDevices = core::onProfileDevices,
        onProfileDisconnected = core::onProfileDisconnected,
    )

    @Volatile
    private var started = false
    private val owners = PhoneLinkMonitorOwners()

    override val snapshot: StateFlow<PhoneLinkSignals> = core.snapshot

    private val receiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            if (!started) return
            when (intent.action) {
                BluetoothDevice.ACTION_ACL_CONNECTED -> {
                    val address = intent.deviceAddress() ?: return
                    core.onAclConnected(address)
                }

                BluetoothDevice.ACTION_ACL_DISCONNECTED -> {
                    val address = intent.deviceAddress() ?: return
                    core.onAclDisconnected(address)
                }

                BluetoothAdapter.ACTION_STATE_CHANGED -> onAdapterStateChanged(intent)

                BluetoothA2dp.ACTION_CONNECTION_STATE_CHANGED ->
                    onAudioProfileStateChanged(intent, BluetoothProfile.A2DP)

                BluetoothHeadset.ACTION_CONNECTION_STATE_CHANGED ->
                    onAudioProfileStateChanged(intent, BluetoothProfile.HEADSET)
            }
        }
    }

    @Synchronized
    override fun start() {
        if (!owners.acquire()) return
        core.start()
        ContextCompat.registerReceiver(
            context,
            receiver,
            IntentFilter().apply {
                addAction(BluetoothDevice.ACTION_ACL_CONNECTED)
                addAction(BluetoothDevice.ACTION_ACL_DISCONNECTED)
                addAction(BluetoothAdapter.ACTION_STATE_CHANGED)
                addAction(BluetoothA2dp.ACTION_CONNECTION_STATE_CHANGED)
                addAction(BluetoothHeadset.ACTION_CONNECTION_STATE_CHANGED)
            },
            // These protected broadcasts may come from the privileged Bluetooth process outside the system UID.
            ContextCompat.RECEIVER_EXPORTED,
        )
        started = true
        refresh(replaceProfileSubscriptions = true)
    }

    @Synchronized
    override fun stop() {
        if (!owners.release() || !started) return
        started = false
        try {
            context.unregisterReceiver(receiver)
        } catch (_: IllegalArgumentException) {
        }
        profileDevices.close()
        core.stop()
    }

    override fun refresh() = refresh(replaceProfileSubscriptions = false)

    private fun refresh(replaceProfileSubscriptions: Boolean) {
        if (!started) return
        val scan = scan()
        if (!scan.access.canReadAudioProfiles()) {
            profileDevices.close()
            core.applyScan(scan.access, scan.profileAddresses)
            return
        }
        val openNew = replaceProfileSubscriptions || !snapshot.value.access.canReadAudioProfiles()
        if (openNew) {
            profileDevices.close()
            core.onNewProfileSubscription()
        }
        core.applyScan(scan.access, scan.profileAddresses)
        if (openNew) profileDevices.open()
        profileDevices.reread()
    }

    private fun onAdapterStateChanged(intent: Intent) {
        when (intent.getIntExtra(BluetoothAdapter.EXTRA_STATE, BluetoothAdapter.ERROR)) {
            BluetoothAdapter.STATE_OFF -> {
                profileDevices.close()
                core.onAdapterOff()
            }

            BluetoothAdapter.STATE_ON -> {
                core.onAdapterOn()
                refresh(replaceProfileSubscriptions = true)
            }
        }
    }

    @SuppressLint("MissingPermission")
    private fun onAudioProfileStateChanged(intent: Intent, profile: Int) {
        val state = intent.getIntExtra(BluetoothProfile.EXTRA_STATE, BluetoothAdapter.ERROR)
        val address = intent.deviceAddress() ?: return
        val enabled = try {
            bluetoothManager?.adapter?.isEnabled == true
        } catch (_: SecurityException) {
            false
        }
        if (!enabled) return

        val previousState = intent.getIntExtra(BluetoothProfile.EXTRA_PREVIOUS_STATE, BluetoothAdapter.ERROR)
        val previouslyConnected = previousState == BluetoothProfile.STATE_CONNECTED
        when (state) {
            BluetoothProfile.STATE_CONNECTED -> core.onAudioProfileConnected(profile, address)

            BluetoothProfile.STATE_DISCONNECTING -> if (previouslyConnected) {
                core.onAudioProfileDisconnecting(profile, address)
            }

            BluetoothProfile.STATE_DISCONNECTED ->
                core.onAudioProfileDisconnected(profile, address, previouslyConnected)
        }
    }

    @SuppressLint("MissingPermission")
    private fun scan(): PhoneLinkScan {
        val manager = bluetoothManager ?: return PhoneLinkScan(BluetoothAccess.Unsupported, emptySet())
        val adapter = manager.adapter ?: return PhoneLinkScan(BluetoothAccess.Unsupported, emptySet())
        if (!hasBluetoothPermission()) return PhoneLinkScan(BluetoothAccess.PermissionDenied, emptySet())
        val enabled = try {
            adapter.isEnabled
        } catch (_: SecurityException) {
            return PhoneLinkScan(BluetoothAccess.PermissionDenied, emptySet())
        }
        if (!enabled) return PhoneLinkScan(BluetoothAccess.Off, emptySet())

        val gattDevices = try {
            profileDevices.gattDevices()
        } catch (_: SecurityException) {
            return PhoneLinkScan(BluetoothAccess.PermissionDenied, emptySet())
        }
        if (gattDevices == null) return PhoneLinkScan(BluetoothAccess.Unknown, emptySet())
        return PhoneLinkScan(BluetoothAccess.Ready, gattDevices.toSet())
    }

    private fun hasBluetoothPermission(): Boolean {
        val permission = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            Manifest.permission.BLUETOOTH_CONNECT
        } else {
            Manifest.permission.BLUETOOTH
        }
        return ContextCompat.checkSelfPermission(context, permission) == PackageManager.PERMISSION_GRANTED
    }

    @SuppressLint("MissingPermission")
    private fun Intent.deviceAddress(): String? = try {
        IntentCompat.getParcelableExtra(this, BluetoothDevice.EXTRA_DEVICE, BluetoothDevice::class.java)?.address
            ?.takeIf(BluetoothAdapter::checkBluetoothAddress)
    } catch (_: BadParcelableException) {
        null
    } catch (_: SecurityException) {
        null
    }
}

private data class PhoneLinkScan(val access: BluetoothAccess, val profileAddresses: Set<String>)

/** Reference count of the monitor's owners; the adapter is observed while at least one owner is active. */
internal class PhoneLinkMonitorOwners {
    private var count = 0

    /** Registers an owner and returns true when this is the first active owner. */
    fun acquire(): Boolean {
        count += 1
        return count == 1
    }

    /** Removes an owner and returns true when no owner remains. */
    fun release(): Boolean {
        if (count > 0) count -= 1
        return count == 0
    }
}
