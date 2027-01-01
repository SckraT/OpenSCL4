package io.github.sckrat.openscl4.features.modular

import java.util.UUID

/**
 * The resolved target one modular session opens.
 *
 * The target is decided before any socket is opened: [DemoA3954] is the explicit virtual demonstration
 * device, [Rfcomm] is a paired device reached over Android RFCOMM. The address is the identity of the
 * connection, so two devices of one model are two targets.
 */
sealed interface ModularSessionTarget {
    /** The explicitly selected virtual Liberty 4 Pro demonstration device. */
    data object DemoA3954 : ModularSessionTarget

    /**
     * A paired device reached over Android RFCOMM.
     *
     * [serviceUuid] is the RFCOMM service UUID selected from the device's discovered services; it is
     * passed to `createRfcommSocketToServiceRecord` and carries the connection metadata that selects the
     * public code of the D1202 family.
     *
     * [ambiguousModel] is true when both recorded D1202-family service UUIDs were reported. The real
     * [serviceUuid] is still opened, but the bridge receives no model hint, so the shared Rust
     * identity rule keeps the session read-only instead of guessing a public code.
     */
    data class Rfcomm(val macAddress: String, val serviceUuid: UUID, val ambiguousModel: Boolean = false) :
        ModularSessionTarget {
        /** The address is a connection key only: it must not reach a log, error or surface. */
        override fun toString(): String = "Rfcomm(serviceUuid=$serviceUuid)"
    }
}
