package io.github.sckrat.openscl4.features.autoconnect

import android.util.Log
import io.github.sckrat.openscl4.android.BluetoothProfileDevices
import io.github.sckrat.openscl4.android.BluetoothProfiles
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

/**
 * Connects devices that were already connected when autoconnect started: Android does not repeat their ACL broadcast.
 * GATT devices are read on [start]; each classic profile reports once its proxy connects, and the proxy is then
 * released, since devices and profiles that connect later arrive through [BluetoothConnectionReceiver]. [stop]
 * releases proxies still pending.
 */
internal class AutoConnectReconciler(
    bluetooth: BluetoothProfiles,
    private val coordinator: AutoConnectEventRouter,
    private val scope: CoroutineScope,
) {
    companion object {
        private const val TAG = "AutoConnectReconciler"
    }

    private val profileDevices = BluetoothProfileDevices(
        bluetooth = bluetooth,
        onProfileDevices = ::onProfileDevices,
    )
    private var scanSequence = 0L

    fun start() {
        scanSequence = coordinator.observationSequence()
        profileDevices.open()
        val gattDevices = try {
            profileDevices.gattDevices()
        } catch (ex: SecurityException) {
            Log.e(TAG, "Missing permission to read connected Bluetooth devices", ex)
            null
        }
        reconcile(gattDevices.orEmpty())
    }

    fun stop() {
        profileDevices.close()
    }

    private fun onProfileDevices(profile: Int, addresses: List<String>) {
        profileDevices.close(profile)
        reconcile(addresses)
    }

    private fun reconcile(addresses: List<String>) {
        val observedAt = scanSequence
        scope.launch {
            try {
                coordinator.reconcileConnectedDevices(addresses, observedAt)
            } catch (ex: CancellationException) {
                throw ex
            } catch (ex: Exception) {
                Log.e(TAG, "error reconciling connected devices", ex)
            }
        }
    }
}
