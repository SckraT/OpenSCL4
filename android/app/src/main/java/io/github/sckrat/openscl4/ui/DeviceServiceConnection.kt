package io.github.sckrat.openscl4.ui

import android.content.ComponentName
import android.content.ServiceConnection
import android.os.IBinder
import io.github.sckrat.openscl4.features.modular.DeviceSessionState
import io.github.sckrat.openscl4.features.soundcoredevice.service.DeviceService
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch

class DeviceServiceConnection(private val onBindingLost: () -> Unit = {}) :
    ServiceConnection,
    AutoCloseable {
    val sessionStateFlow = MutableStateFlow<DeviceSessionState?>(null)
    val modularTargetAddressFlow = MutableStateFlow<String?>(null)
    private var serviceConnectionScope: CoroutineScope? = null

    override fun onServiceConnected(name: ComponentName?, binder: IBinder?) {
        val myServiceBinder = binder as? DeviceService.MyBinder ?: run {
            onNullBinding(name)
            return
        }
        val service = myServiceBinder.getService()

        serviceConnectionScope?.cancel()
        serviceConnectionScope = CoroutineScope(Job() + Dispatchers.Main)

        serviceConnectionScope?.launch {
            service.sessionState.collect { state ->
                this@DeviceServiceConnection.sessionStateFlow.value = state
            }
        }
        serviceConnectionScope?.launch {
            service.modularTargetAddress.collect { address ->
                this@DeviceServiceConnection.modularTargetAddressFlow.value = address
            }
        }
    }

    override fun onBindingDied(name: ComponentName?) {
        onServiceDisconnected(name)
    }

    override fun onNullBinding(name: ComponentName?) {
        onServiceDisconnected(name)
    }

    override fun onServiceDisconnected(name: ComponentName?) {
        close()
        onBindingLost()
    }

    override fun close() {
        serviceConnectionScope?.cancel()
        serviceConnectionScope = null
        sessionStateFlow.value = null
        modularTargetAddressFlow.value = null
    }
}
