package com.oppzippy.openscq30.features.modular

import android.Manifest
import android.bluetooth.BluetoothManager
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import android.util.Log
import androidx.core.app.ActivityCompat
import com.oppzippy.openscq30.features.soundcoredevice.connectionBackends
import com.oppzippy.openscq30.lib.bindings.ModularDiscoveredDevice
import com.oppzippy.openscq30.lib.bindings.ModularDiscovery
import com.oppzippy.openscq30.lib.bindings.ModularDiscoveryException
import com.oppzippy.openscq30.lib.bindings.ModularDiscoveryRequest
import com.oppzippy.openscq30.lib.bindings.ModularDiscoverySource
import com.oppzippy.openscq30.lib.bindings.OpenScq30Session
import com.oppzippy.openscq30.lib.wrapper.ConnectionDescriptor
import dagger.Lazy
import java.util.UUID
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** Typed failure of one modular discovery search; it never carries an address or a name. */
enum class DiscoveryFailure {
    PERMISSION_DENIED,
    BLUETOOTH_DISABLED,
    UNAVAILABLE,
    EMPTY,
    CANCELLED,
    STALE,
    RUNTIME_UNAVAILABLE,
}

/** A typed discovery refusal; Kotlin logs the failure, and user-visible text stays out of scope. */
class DiscoveryException(val failure: DiscoveryFailure) : Exception(failure.name)

private const val DISCOVERY_TAG = "ModularDeviceSelectionDiscovery"

private fun logDiscoveryFailure(failure: DiscoveryFailure) {
    Log.w(DISCOVERY_TAG, "modular discovery failed: $failure")
}

/** One compatible connection variant returned by the shared discovery. */
data class DiscoveryVariant(
    val address: String,
    val name: String,
    val serviceUuid: UUID,
    val selectedModel: String?,
    val ambiguousModels: List<String>,
    val isSuggested: Boolean,
)

/** Options of one discovery search; the model only marks matching devices as suggested. */
data class DeviceDiscoveryRequest(val nameQuery: String?, val model: String?)

/** Synchronous surface of the generated discovery, replaceable in JVM tests. */
internal interface DiscoveryBridge {
    fun search(request: DeviceDiscoveryRequest): List<DiscoveryVariant>

    fun cancel()
}

/** Production bridge over the generated UniFFI discovery. */
internal class UniFfiDiscoveryBridge(private val discovery: ModularDiscovery) : DiscoveryBridge {
    override fun search(request: DeviceDiscoveryRequest): List<DiscoveryVariant> = try {
        val snapshot = discovery.search(
            ModularDiscoveryRequest(
                nameQuery = request.nameQuery,
                requestedModel = request.model,
            ),
        )
        discovery.validate(snapshot)
        snapshot.variants().map { variant ->
            DiscoveryVariant(
                address = variant.address,
                name = variant.name,
                serviceUuid = variant.serviceUuid,
                selectedModel = variant.selectedModel,
                ambiguousModels = variant.ambiguousModels,
                isSuggested = variant.isSuggested,
            )
        }
    } catch (error: ModularDiscoveryException) {
        throw error.toDiscoveryException()
    }

    override fun cancel() = discovery.cancel()
}

internal fun ModularDiscoveryException.toDiscoveryException(): DiscoveryException = when (this) {
    is ModularDiscoveryException.PermissionDenied ->
        DiscoveryException(DiscoveryFailure.PERMISSION_DENIED)

    is ModularDiscoveryException.BluetoothDisabled ->
        DiscoveryException(DiscoveryFailure.BLUETOOTH_DISABLED)

    is ModularDiscoveryException.Unavailable ->
        DiscoveryException(DiscoveryFailure.UNAVAILABLE)

    is ModularDiscoveryException.Empty ->
        DiscoveryException(DiscoveryFailure.EMPTY)

    is ModularDiscoveryException.Cancelled ->
        DiscoveryException(DiscoveryFailure.CANCELLED)

    is ModularDiscoveryException.Stale ->
        DiscoveryException(DiscoveryFailure.STALE)

    is ModularDiscoveryException.RuntimeUnavailable ->
        DiscoveryException(DiscoveryFailure.RUNTIME_UNAVAILABLE)
}

/**
 * Kotlin side of the platform discovery source.
 *
 * Reads the bonded devices and their reported service UUIDs; permissions and adapter state are
 * checked before any Bluetooth call. Refusals throw the typed bridge error and never fall back to
 * a demonstration device. Addresses and names are never logged.
 */
internal class AndroidModularDiscoverySource(
    private val context: Context,
    private val sdkInt: Int = Build.VERSION.SDK_INT,
    private val hasPermission: (String) -> Boolean = { permission ->
        ActivityCompat.checkSelfPermission(context, permission) == PackageManager.PERMISSION_GRANTED
    },
) : ModularDiscoverySource {
    override suspend fun discover(): List<ModularDiscoveredDevice> = withContext(Dispatchers.IO) {
        if (sdkInt >= Build.VERSION_CODES.S && !hasPermission(Manifest.permission.BLUETOOTH_CONNECT)) {
            throw ModularDiscoveryException.PermissionDenied()
        }
        if (
            sdkInt in Build.VERSION_CODES.Q..Build.VERSION_CODES.R &&
            !hasPermission(Manifest.permission.ACCESS_FINE_LOCATION)
        ) {
            throw ModularDiscoveryException.PermissionDenied()
        }
        val manager = context.getSystemService(BluetoothManager::class.java)
            ?: throw ModularDiscoveryException.Unavailable()
        val adapter = manager.adapter ?: throw ModularDiscoveryException.Unavailable()
        if (!adapter.isEnabled) throw ModularDiscoveryException.BluetoothDisabled()
        val bonded = try {
            adapter.bondedDevices
        } catch (_: SecurityException) {
            throw ModularDiscoveryException.PermissionDenied()
        } ?: throw ModularDiscoveryException.Unavailable()
        bonded.map { device ->
            val name = try {
                device.name
            } catch (_: SecurityException) {
                throw ModularDiscoveryException.PermissionDenied()
            }
            val services = try {
                device.uuids
            } catch (_: SecurityException) {
                throw ModularDiscoveryException.PermissionDenied()
            }?.map { it.uuid } ?: emptyList()
            ModularDiscoveredDevice(
                address = device.address,
                name = name ?: "",
                services = services,
            )
        }
    }
}

/** Lists the devices offered by the add-device screen through shared discovery or the legacy session. */
interface DeviceSelectionDiscovery {
    suspend fun listDevices(model: String, isDemoMode: Boolean, scope: CoroutineScope): List<ConnectionDescriptor>
}

/**
 * The modular add-device discovery.
 *
 * A demonstration request offers only the virtual A3954 descriptor the modular bridge can open.
 * A real request runs the shared discovery; every refusal (permission, disabled adapter, empty
 * list, cancellation, stale snapshot) is an empty list and never substitutes the demo device.
 */
internal class ModularDeviceSelectionDiscovery(
    private val bridge: DiscoveryBridge,
    private val demoDescriptor: (String) -> ConnectionDescriptor?,
    private val unknownName: () -> String,
    private val ioDispatcher: CoroutineDispatcher = Dispatchers.IO,
    private val onFailure: (DiscoveryFailure) -> Unit = ::logDiscoveryFailure,
) {
    suspend fun listDevices(model: String, isDemoMode: Boolean): List<ConnectionDescriptor> {
        if (isDemoMode) {
            return demoDescriptor(model)?.let(::listOf) ?: emptyList()
        }
        return try {
            withContext(ioDispatcher) {
                bridge.search(DeviceDiscoveryRequest(nameQuery = null, model = model))
            }.map { variant ->
                ConnectionDescriptor(
                    name = variant.name.ifBlank { unknownName() },
                    macAddress = variant.address,
                )
            }
        } catch (cancellation: CancellationException) {
            // A search still running in the shared discovery is cancelled; its late result is dropped.
            runCatching { bridge.cancel() }
            throw cancellation
        } catch (error: DiscoveryException) {
            onFailure(error.failure)
            emptyList()
        }
    }
}

/** Chooses the modular discovery or the unchanged legacy session from the current preference. */
internal class AppDeviceSelectionDiscovery(
    private val isModular: () -> Boolean,
    private val modular: ModularDeviceSelectionDiscovery,
    private val legacySession: Lazy<OpenScq30Session>,
    private val application: Context,
) : DeviceSelectionDiscovery {
    override suspend fun listDevices(
        model: String,
        isDemoMode: Boolean,
        scope: CoroutineScope,
    ): List<ConnectionDescriptor> = if (isModular()) {
        modular.listDevices(model, isDemoMode)
    } else if (isDemoMode) {
        legacySession.get().listDemoDevices(model)
    } else {
        legacySession.get().listDevicesWithBackends(connectionBackends(application, scope), model)
    }
}
