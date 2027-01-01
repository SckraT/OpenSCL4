package io.github.sckrat.openscl4.features.phonelink

import io.github.sckrat.openscl4.android.DiagnosticsLog

/** One phone-link gate state without any device identity. */
internal data class PhoneLinkGateObservation(
    val blocked: Boolean,
    val physicalBlocked: Boolean,
    val needsFreshSync: Boolean,
    val access: BluetoothAccess,
    val profileAddressesEmpty: Boolean,
    val aclAddressesEmpty: Boolean,
)

/**
 * Logs the phone-link gate only when its observable state changes.
 *
 * The screens, the service and the system surfaces each keep a gate instance for the same shared
 * state; this object deduplicates across them so one transition writes one logcat line. It never
 * receives or formats a device address.
 */
internal object PhoneLinkGateDiagnostics {
    private const val TAG = "PhoneLinkGate"

    private var last: PhoneLinkGateObservation? = null

    @Synchronized
    fun observe(observation: PhoneLinkGateObservation) {
        if (observation == last) return
        last = observation
        DiagnosticsLog.info(TAG, format("state", observation))
    }

    @Synchronized
    fun reset() {
        val previous = last ?: return
        last = null
        DiagnosticsLog.info(TAG, format("reset", previous))
    }

    private fun format(event: String, observation: PhoneLinkGateObservation): String =
        "gate $event blocked=${observation.blocked} " +
            "physicalBlocked=${observation.physicalBlocked} " +
            "needsFreshSync=${observation.needsFreshSync} " +
            "access=${observation.access} " +
            "profileAddressesEmpty=${observation.profileAddressesEmpty} " +
            "aclAddressesEmpty=${observation.aclAddressesEmpty}"
}
