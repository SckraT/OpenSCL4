package com.oppzippy.openscq30.ui.deviceselection

import android.app.Activity
import android.app.Application
import android.companion.AssociationInfo
import android.companion.AssociationRequest
import android.companion.BluetoothDeviceFilter
import android.companion.CompanionDeviceManager
import android.content.IntentSender
import android.util.Log
import android.widget.Toast
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.oppzippy.openscq30.MainActivity
import com.oppzippy.openscq30.R
import com.oppzippy.openscq30.features.autoconnect.observeCompanionPresenceForAutoconnect
import com.oppzippy.openscq30.features.migration.LegacyProfileMigration
import com.oppzippy.openscq30.features.modular.DeviceSelectionDiscovery
import com.oppzippy.openscq30.features.modular.SavedDevicesCatalog
import com.oppzippy.openscq30.features.modular.SavedDevicesCatalogException
import com.oppzippy.openscq30.features.modular.SavedDevicesFailure
import com.oppzippy.openscq30.features.phonelink.AndroidPhoneLinkMonitor
import com.oppzippy.openscq30.features.phonelink.BluetoothAccess
import com.oppzippy.openscq30.features.preferences.Preferences
import com.oppzippy.openscq30.lib.bindings.AndroidDatabaseMigrationException
import com.oppzippy.openscq30.lib.bindings.AndroidDatabaseRecoveryCandidate
import com.oppzippy.openscq30.lib.hilt.AndroidDatabasePath
import com.oppzippy.openscq30.lib.wrapper.ConnectionDescriptor
import com.oppzippy.openscq30.lib.wrapper.PairedDevice
import com.oppzippy.openscq30.ui.utils.ToastHandler
import com.oppzippy.openscq30.widget.SettingWidget
import dagger.hilt.android.lifecycle.HiltViewModel
import javax.inject.Inject
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

@HiltViewModel
class DeviceSelectionViewModel @Inject constructor(
    private val application: Application,
    private val deviceCatalog: SavedDevicesCatalog,
    private val deviceDiscovery: DeviceSelectionDiscovery,
    private val toastHandler: ToastHandler,
    private val preferences: Preferences,
    private val phoneLinkMonitor: AndroidPhoneLinkMonitor,
    private val databasePath: AndroidDatabasePath,
    private val profileMigration: LegacyProfileMigration,
) : AndroidViewModel(application) {
    companion object {
        const val TAG = "DeviceSelectionViewModel"
    }

    private val _pairedDevices = MutableStateFlow<List<PairedDevice>?>(null)
    val pairedDevices = _pairedDevices.asStateFlow()
    private val _catalogFailure = MutableStateFlow<SavedDevicesFailure?>(null)
    val catalogFailure = _catalogFailure.asStateFlow()
    private val catalogRefreshMutex = Mutex()
    private val _databaseCandidates = MutableStateFlow<List<AndroidDatabaseRecoveryCandidate>>(emptyList())
    val databaseCandidates = _databaseCandidates.asStateFlow()
    private val _databaseRecoveryBusy = MutableStateFlow(false)
    val databaseRecoveryBusy = _databaseRecoveryBusy.asStateFlow()

    private val activeDeviceState = MutableStateFlow<ActiveDevice?>(null)
    private val featuredDevicePinner = FeaturedDevicePinner()

    /** The device the user opened most recently, featured at the top of the list while nothing is connected. */
    val lastDeviceMacAddress = preferences.lastDeviceMacAddressFlow

    /** Everything "My devices" draws: the two status axes, the ordered rows and the global Bluetooth access. */
    val deviceListState: StateFlow<DeviceListState> = combine(
        pairedDevices,
        phoneLinkMonitor.snapshot,
        activeDeviceState,
        lastDeviceMacAddress,
    ) { devices, signals, activeDevice, lastDeviceMacAddress ->
        val deviceList = devices.orEmpty()
        val appControl = activeDevice.toAppControlSnapshot()
        val pinned = featuredDevicePinner.pinnedFeaturedMacAddress(deviceList, appControl, lastDeviceMacAddress)
        val state = DeviceListPresenter.present(
            devices = deviceList,
            phoneLink = signals,
            appControl = appControl,
            lastDeviceMacAddress = lastDeviceMacAddress,
            isLoading = devices == null,
            featuredMacAddress = pinned,
        )
        if (pinned == null || !state.featured?.device?.macAddress.equals(pinned, ignoreCase = true)) {
            featuredDevicePinner.remember(state, deviceList, appControl, lastDeviceMacAddress)
        }
        state
    }.stateIn(
        viewModelScope,
        SharingStarted.WhileSubscribed(5_000),
        DeviceListState(
            access = BluetoothAccess.Unknown,
            featured = null,
            others = emptyList(),
            isLoading = true,
        ),
    )

    fun rememberLastDevice(macAddress: String) {
        preferences.lastDeviceMacAddress = macAddress
    }

    fun setActiveDevice(device: ActiveDevice?) {
        activeDeviceState.value = device
    }

    fun startPhoneLinkMonitor() {
        featuredDevicePinner.reset()
        phoneLinkMonitor.start()
    }

    fun stopPhoneLinkMonitor() {
        phoneLinkMonitor.stop()
    }

    fun refreshPhoneLink() {
        phoneLinkMonitor.refresh()
    }

    init {
        viewModelScope.launch { refreshPairedDevices() }

        viewModelScope.launch {
            val widget = SettingWidget()
            // TODO instead make this a global event of some sort that can be subscribed to
            pairedDevices.collectLatest { devices ->
                if (devices != null) {
                    widget.updatePairedDevices(application)
                }
            }
        }
    }

    fun pair(activity: Activity, pairedDevice: PairedDevice, onPaired: () -> Unit) {
        viewModelScope.launch {
            try {
                if (pairedDevice.isDemo) {
                    pairDemo(pairedDevice, onPaired)
                } else {
                    pairReal(activity, pairedDevice, onPaired)
                }
                refreshPairedDevices()
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (ex: SavedDevicesCatalogException) {
                Log.e(TAG, "error pairing with ${pairedDevice.model}: ${ex.failure}")
                toastHandler.add(R.string.error_pairing, Toast.LENGTH_SHORT)
            }
        }
    }

    private suspend fun pairDemo(pairedDevice: PairedDevice, onPaired: () -> Unit) {
        deviceCatalog.pair(pairedDevice)
        onPaired()
    }

    /**
     * Common tail of both association callbacks: record the pairing and make sure a device that was paired while
     * autoconnect was already on starts being observed for presence, which nothing else would do for it.
     */
    private fun onDevicePaired(pairedDevice: PairedDevice, onPaired: () -> Unit) {
        viewModelScope.launch {
            try {
                deviceCatalog.pair(pairedDevice)
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (ex: SavedDevicesCatalogException) {
                Log.e(TAG, "error pairing with ${pairedDevice.model}: ${ex.failure}")
                toastHandler.add(R.string.error_pairing, Toast.LENGTH_SHORT)
                return@launch
            }
            refreshPairedDevices()
            if (preferences.autoConnect) {
                observeCompanionPresenceForAutoconnect(application)
            }
            onPaired()
        }
    }

    private fun pairReal(activity: Activity, pairedDevice: PairedDevice, onPaired: () -> Unit) {
        val pairingRequest = AssociationRequest.Builder()
            .apply {
                this.setSingleDevice(true)
                this.addDeviceFilter(
                    BluetoothDeviceFilter.Builder().apply {
                        this.setAddress(pairedDevice.macAddress)
                    }.build(),
                )
            }
            .build()
        val deviceManager = activity.getSystemService(CompanionDeviceManager::class.java)
        deviceManager.associate(
            pairingRequest,
            object : CompanionDeviceManager.Callback() {
                @Deprecated(
                    "Deprecated in Java",
                    ReplaceWith(
                        "super.onDeviceFound(intentSender)",
                        "android.companion.CompanionDeviceManager.Callback",
                    ),
                )
                override fun onAssociationCreated(associationInfo: AssociationInfo) {
                    onDevicePaired(pairedDevice, onPaired)
                }

                @Deprecated("Deprecated in Java")
                override fun onDeviceFound(intentSender: IntentSender) {
                    MainActivity.onPaired = {
                        onDevicePaired(pairedDevice, onPaired)
                    }
                    activity.startIntentSenderForResult(
                        intentSender,
                        0,
                        null,
                        0,
                        0,
                        0,
                    )
                }

                override fun onFailure(error: CharSequence?) {
                    Log.w(TAG, "error pairing: $error")
                    toastHandler.add(R.string.error_pairing, Toast.LENGTH_SHORT)
                }
            },
            null,
        )
    }

    fun unpair(activity: Activity, pairedDevice: PairedDevice, onUnpaired: () -> Unit = {}) {
        viewModelScope.launch {
            try {
                deviceCatalog.unpair(pairedDevice.macAddress)
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (ex: SavedDevicesCatalogException) {
                Log.e(TAG, "error unpairing ${pairedDevice.model}: ${ex.failure}")
                toastHandler.add(R.string.error_pairing, Toast.LENGTH_SHORT)
                return@launch
            }
            // Unpair before removing the association, since if something goes wrong, it's less broken to still be
            // associated but not be paired with openscq30_lib rather than the other way around. The other way around would
            // show the user a device available to connect to that we can't actually connect to.
            onUnpaired()
            refreshPairedDevices()
            if (!pairedDevice.isDemo) {
                val deviceManager = activity.getSystemService(CompanionDeviceManager::class.java)
                // CompanionDeviceManager.disassociate is case sensitive
                deviceManager
                    .associations
                    .find { it.equals(pairedDevice.macAddress, ignoreCase = true) }
                    ?.let {
                        Log.i(TAG, "disassociating from $it")
                        deviceManager.disassociate(it)
                    }
            }
        }
    }

    fun refreshPairedDevices() {
        viewModelScope.launch {
            catalogRefreshMutex.withLock { refreshCatalog() }
        }
    }

    private suspend fun refreshCatalog() {
        try {
            _pairedDevices.value = deviceCatalog.list()
            _catalogFailure.value = null
            _databaseCandidates.value = emptyList()
        } catch (cancellation: CancellationException) {
            throw cancellation
        } catch (ex: SavedDevicesCatalogException) {
            Log.w(TAG, "error reading paired devices: ${ex.failure}")
            _catalogFailure.value = ex.failure
            _databaseCandidates.value = if (ex.failure == SavedDevicesFailure.DATABASE_AMBIGUOUS) {
                try {
                    withContext(Dispatchers.IO) { databasePath.candidates() }
                } catch (_: AndroidDatabaseMigrationException) {
                    // A concurrently restored or invalid source cannot be offered as a choice.
                    emptyList()
                }
            } else {
                emptyList()
            }
        }
    }

    fun recoverDatabase(choice: AndroidDatabaseRecoveryCandidate) {
        if (_databaseRecoveryBusy.value) return
        _databaseRecoveryBusy.value = true
        viewModelScope.launch {
            try {
                catalogRefreshMutex.withLock {
                    try {
                        withContext(Dispatchers.IO) { databasePath.recover(choice) }
                        profileMigration.ensureMigrated()
                        refreshCatalog()
                    } catch (failure: AndroidDatabaseMigrationException) {
                        // Never select a different database on a stale or failed explicit choice.
                        _databaseCandidates.value = emptyList()
                        _catalogFailure.value = when (failure) {
                            is AndroidDatabaseMigrationException.Ambiguous -> SavedDevicesFailure.DATABASE_AMBIGUOUS
                            is AndroidDatabaseMigrationException.InvalidDatabase -> SavedDevicesFailure.DATABASE_INVALID
                            is AndroidDatabaseMigrationException.Io -> SavedDevicesFailure.DATABASE_IO
                        }
                    }
                }
            } finally {
                _databaseRecoveryBusy.value = false
            }
        }
    }

    suspend fun listDevices(model: String, isDemoMode: Boolean): List<ConnectionDescriptor> =
        deviceDiscovery.listDevices(model, isDemoMode)
}
