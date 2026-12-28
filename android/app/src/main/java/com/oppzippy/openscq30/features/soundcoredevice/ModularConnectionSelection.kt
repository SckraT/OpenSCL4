package com.oppzippy.openscq30.features.soundcoredevice

import android.Manifest
import android.bluetooth.BluetoothManager
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.app.ActivityCompat
import com.oppzippy.openscq30.features.modular.ModularSessionTarget
import com.oppzippy.openscq30.features.phonelink.canonicalMacAddress
import com.oppzippy.openscq30.lib.bindings.ModularIoStage
import com.oppzippy.openscq30.lib.bindings.ModularSessionFailure
import com.oppzippy.openscq30.lib.bindings.ModularTransportFailure
import com.oppzippy.openscq30.lib.wrapper.PairedDevice
import java.util.UUID
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** The backend chosen for a saved-device selection, before any socket is opened. */
internal enum class ConnectionBackend {
    /** The unchanged legacy path, which stays the release default until #278. */
    LEGACY,

    /** The modular session over the Android RFCOMM transport. */
    MODULAR_REAL,

    /** The explicit virtual A3954 demo of the modular session. */
    MODULAR_DEMO,
}

/**
 * The one rule that chooses the backend of a saved-device selection.
 *
 * Closed mode is an explicit opt-in and defaults to off: without it the legacy path is used exactly as
 * before (#278 switches the default). Inside closed mode a saved demonstration record is the explicit
 * demo choice and opens only the virtual A3954; every other saved device is a real RFCOMM target. A
 * failed real connection is never retried through the simulator or the legacy path.
 */
internal fun selectConnectionBackend(closedMode: Boolean, savedDevice: PairedDevice): ConnectionBackend = when {
    !closedMode -> ConnectionBackend.LEGACY
    savedDevice.isDemo -> ConnectionBackend.MODULAR_DEMO
    else -> ConnectionBackend.MODULAR_REAL
}

/**
 * The RFCOMM service selection of the physical target.
 *
 * Mirrors the shared Rust rule the legacy `Dynamic` strategy uses
 * (`SoundcoreDeviceConfig::default`): the Soundcore vendor RFCOMM service when
 * `BluetoothDevice.uuids` exposes one, otherwise the serial-port profile. The record must come from the
 * device, never from the saved model code or the device name: the D1202 and D1202C public codes share
 * one driver and are distinguished only by the vendor UUID the connected device reports.
 */
internal object RfcommServiceUuid {
    /** The serial-port profile the legacy strategy falls back to. */
    val SERIAL_PORT: UUID = UUID.fromString("00001101-0000-1000-8000-00805f9b34fb")

    /** The Soundcore vendor RFCOMM UUID prefix (`VENDOR_RFCOMM_UUID` in the shared core). */
    private val VENDOR: UUID = UUID.fromString("0cf12d31-fac3-4553-bd80-d6832e700000")
    private val VENDOR_MASK: UUID = UUID.fromString("ffffffff-ffff-ffff-ffff-fffffff00000")

    /** Recorded service ID of the P31i (`D1202_SERVICE_ID` in the shared core). */
    private val D1202_SERVICE: UUID = UUID.fromString("0cf12d31-fac3-4553-bd80-d6832e7d1202")

    /** Recorded service ID of the R60i NC (`D1202C_SERVICE_ID` in the shared core). */
    private val D1202C_SERVICE: UUID = UUID.fromString("0cf12d31-fac3-4553-bd80-d6832e71202c")

    /** Whether [serviceUuid] carries the Soundcore vendor RFCOMM prefix. */
    fun isSoundcoreVendor(serviceUuid: UUID): Boolean =
        (serviceUuid.mostSignificantBits and VENDOR_MASK.mostSignificantBits) ==
            (VENDOR.mostSignificantBits and VENDOR_MASK.mostSignificantBits) &&
            (serviceUuid.leastSignificantBits and VENDOR_MASK.leastSignificantBits) ==
            (VENDOR.leastSignificantBits and VENDOR_MASK.leastSignificantBits)

    /**
     * Selects the service to open from the UUIDs `BluetoothDevice.uuids` reports: the first Soundcore
     * vendor RFCOMM service when the device exposes one, otherwise the serial-port profile. The D1202
     * and D1202C records are preserved verbatim, so the session identifies its public code from the
     * UUID instead of the saved model.
     *
     * When both recorded D1202-family service UUIDs are reported, the device is contradictory: no
     * single public code can be selected from its connection metadata. The real family service is
     * still opened, while [isAmbiguousFamily] makes the resolver mark the target ambiguous so the
     * session carries no model hint and the shared Rust identity rule keeps it read-only. The saved
     * model never breaks that ambiguity.
     */
    fun select(discovered: List<UUID>): UUID = discovered
        .filter { it == D1202_SERVICE || it == D1202C_SERVICE }
        .distinct()
        .firstOrNull()
        ?: discovered.firstOrNull(::isSoundcoreVendor)
        ?: SERIAL_PORT

    /** Whether discovery reported both contradictory recorded D1202-family service UUIDs. */
    fun isAmbiguousFamily(discovered: List<UUID>): Boolean = discovered
        .filter { it == D1202_SERVICE || it == D1202C_SERVICE }
        .distinct()
        .size > 1
}

/** What reading the paired device's `BluetoothDevice.uuids` yielded. */
internal sealed interface RfcommServiceDiscovery {
    /** The device reported its service UUIDs. */
    data class Discovered(val serviceUuids: List<UUID>) : RfcommServiceDiscovery

    /** Bluetooth access is denied or was revoked. */
    data object PermissionDenied : RfcommServiceDiscovery

    /** The selected address is not a bonded device of this adapter. */
    data object DeviceNotFound : RfcommServiceDiscovery

    /** The adapter is off or unavailable, or the device did not expose its service list. */
    data object Unavailable : RfcommServiceDiscovery
}

/** Reads the discovered RFCOMM service UUIDs of one paired device. */
internal fun interface RfcommServiceDiscoverySource {
    suspend fun serviceUuids(macAddress: String): RfcommServiceDiscovery
}

/** The result of resolving a saved-device selection into the target of a modular session. */
internal sealed interface ModularTargetResolution {
    /** The target the coordinator opens. */
    data class Selected(val target: ModularSessionTarget) : ModularTargetResolution

    /** The typed cause why no target could be selected; no socket was opened. */
    data class Failed(val failure: ModularSessionFailure) : ModularTargetResolution
}

/**
 * Resolves a selected address into the target a modular session opens.
 *
 * A saved demonstration record is the explicit demo choice: only an A3954 record may open the virtual
 * A3954, so a demonstration record of another model is refused instead of opening another model's
 * simulator or the legacy path. Every other record is a real target: its RFCOMM UUID comes from the
 * device's discovered services, never from the saved model code or its name. The target is resolved
 * before the connector opens a socket, so an unreadable selection ends in a typed cause.
 */
internal class ModularTargetResolver(
    private val savedDevices: suspend () -> List<PairedDevice>,
    private val discovery: RfcommServiceDiscoverySource,
) {
    suspend fun resolve(
        macAddress: String,
        requireRfcomm: Boolean = false,
        onRfcommSelected: (String) -> Unit = {},
    ): ModularTargetResolution {
        val saved = try {
            savedDevices().firstOrNull { it.macAddress.equals(macAddress, ignoreCase = true) }
        } catch (cancellation: CancellationException) {
            throw cancellation
        } catch (_: Exception) {
            // An unreadable saved selection is a typed failure, never a silent switch to a real target.
            return failed(ModularTransportFailure.UNAVAILABLE)
        } ?: return failed(ModularTransportFailure.DEVICE_NOT_FOUND)
        // The closed-mode branch is the single place that picks MODULAR_DEMO or MODULAR_REAL; the
        // resolved target is stored by the coordinator and never chosen a second time for its attempts.
        return when (selectConnectionBackend(closedMode = true, savedDevice = saved)) {
            ConnectionBackend.LEGACY -> failed(ModularTransportFailure.UNAVAILABLE)

            ConnectionBackend.MODULAR_DEMO -> if (!requireRfcomm && isVirtualA3954Demo(saved.model)) {
                ModularTargetResolution.Selected(ModularSessionTarget.DemoA3954)
            } else {
                failed(ModularTransportFailure.UNAVAILABLE)
            }

            ConnectionBackend.MODULAR_REAL -> {
                val address = canonicalMacAddress(macAddress)
                onRfcommSelected(address)
                resolveRfcomm(address)
            }
        }
    }

    /**
     * Re-resolves the current RFCOMM service UUID for an already-selected saved device.
     *
     * Recovery attempts call this instead of reusing the UUID of a previous connection: the
     * device's current discovered services decide D1202 versus D1202C on every new socket, and a
     * now-contradictory device marks its real target ambiguous so Rust keeps it read-only.
     * This only refreshes the real RFCOMM target; it never chooses the legacy backend or the demo.
     */
    suspend fun refreshRfcommTarget(macAddress: String): ModularTargetResolution =
        resolveRfcomm(canonicalMacAddress(macAddress))

    private suspend fun resolveRfcomm(macAddress: String): ModularTargetResolution =
        when (val discovered = discovery.serviceUuids(macAddress)) {
            is RfcommServiceDiscovery.Discovered -> ModularTargetResolution.Selected(
                ModularSessionTarget.Rfcomm(
                    canonicalMacAddress(macAddress),
                    RfcommServiceUuid.select(discovered.serviceUuids),
                    RfcommServiceUuid.isAmbiguousFamily(discovered.serviceUuids),
                ),
            )

            RfcommServiceDiscovery.PermissionDenied -> failed(ModularTransportFailure.ACCESS_DENIED)

            RfcommServiceDiscovery.DeviceNotFound -> failed(ModularTransportFailure.DEVICE_NOT_FOUND)

            RfcommServiceDiscovery.Unavailable -> failed(ModularTransportFailure.UNAVAILABLE)
        }

    private fun failed(failure: ModularTransportFailure): ModularTargetResolution = ModularTargetResolution.Failed(
        ModularSessionFailure.Transport(ModularIoStage.CONNECT, failure),
    )
}

/**
 * The only model with a virtual responder in the Android modular bridge (`openDemo` opens the virtual
 * A3954). A demonstration record of any other model cannot be served by the modular demo.
 */
internal fun isVirtualA3954Demo(model: String): Boolean = model == "SoundcoreA3954" || model == "A3954"

/** Reads the discovered service UUIDs of one bonded device from the Android Bluetooth stack. */
internal class AndroidRfcommServiceDiscovery(
    private val context: Context,
    private val sdkInt: Int = Build.VERSION.SDK_INT,
    private val hasPermission: (String) -> Boolean = { permission ->
        ActivityCompat.checkSelfPermission(context, permission) == PackageManager.PERMISSION_GRANTED
    },
) : RfcommServiceDiscoverySource {
    override suspend fun serviceUuids(macAddress: String): RfcommServiceDiscovery = withContext(Dispatchers.IO) {
        if (sdkInt >= Build.VERSION_CODES.S && !hasPermission(Manifest.permission.BLUETOOTH_CONNECT)) {
            return@withContext RfcommServiceDiscovery.PermissionDenied
        }
        if (sdkInt in Build.VERSION_CODES.Q..Build.VERSION_CODES.R &&
            !hasPermission(Manifest.permission.ACCESS_FINE_LOCATION)
        ) {
            return@withContext RfcommServiceDiscovery.PermissionDenied
        }
        val manager = context.getSystemService(BluetoothManager::class.java)
            ?: return@withContext RfcommServiceDiscovery.Unavailable
        val adapter = manager.adapter ?: return@withContext RfcommServiceDiscovery.Unavailable
        if (!adapter.isEnabled) return@withContext RfcommServiceDiscovery.Unavailable
        val bonded = try {
            adapter.bondedDevices
        } catch (_: SecurityException) {
            return@withContext RfcommServiceDiscovery.PermissionDenied
        } ?: return@withContext RfcommServiceDiscovery.Unavailable
        val device = bonded.firstOrNull { it.address.equals(macAddress, ignoreCase = true) }
            ?: return@withContext RfcommServiceDiscovery.DeviceNotFound
        val uuids = try {
            device.uuids
        } catch (_: SecurityException) {
            return@withContext RfcommServiceDiscovery.PermissionDenied
        } ?: return@withContext RfcommServiceDiscovery.Unavailable
        RfcommServiceDiscovery.Discovered(uuids.map { it.uuid })
    }
}
