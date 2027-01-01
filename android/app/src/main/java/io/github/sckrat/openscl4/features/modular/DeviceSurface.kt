package io.github.sckrat.openscl4.features.modular

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * What the session's system surfaces show, derived from the shared session state flow.
 *
 * The projection never carries a Bluetooth address, a serial number or a peer name: the modular boundary
 * redacts them, and [deviceLabel] falls back to the public model code (or the localized fallback name the
 * surface chooses) when the model is not known.
 */
sealed interface DeviceSurface {
    /** No active session; the surfaces show their inactive state. */
    data object Inactive : DeviceSurface

    /** The session is opening; [deviceLabel] is the last known public model code. */
    data class Connecting(val deviceLabel: String?) : DeviceSurface

    /** The session is ready; [writable] is false for a read-only identity with a retained snapshot. */
    data class Ready(
        val deviceLabel: String?,
        val firmware: String?,
        val mode: SessionMode?,
        val equalizerGains: List<Int>?,
        val ldac: Boolean?,
        val ldacAvailability: SessionAvailability?,
        val writable: Boolean,
        /** The session revision that confirmed these values; actions write against exactly it. */
        val revision: Long = 0L,
        /** The shared catalog of the same confirmed revision; surfaces derive configured values from it. */
        val catalog: List<SessionCatalogEntry> = emptyList(),
    ) : DeviceSurface {
        /** Keeps the catalog's setting values out of logs and copyable representations. */
        override fun toString(): String =
            "Ready(deviceLabel=$deviceLabel, firmware=$firmware, mode=$mode, equalizerGains=$equalizerGains, " +
                "ldac=$ldac, ldacAvailability=$ldacAvailability, writable=$writable, revision=$revision, " +
                "catalogEntries=${catalog.size})"
    }

    /** The session is recovering inside the coordinator's window; the last confirmed values are retained. */
    data class Reconnecting(
        val deviceLabel: String?,
        val firmware: String?,
        val mode: SessionMode?,
        val equalizerGains: List<Int>?,
        val ldac: Boolean?,
        val failure: SessionFailure,
        /** The revision of the last confirmed snapshot; writes stay closed until a fresh Ready revision. */
        val revision: Long = 0L,
        /** The shared catalog of the last confirmed snapshot, shown read-only through recovery. */
        val catalog: List<SessionCatalogEntry> = emptyList(),
    ) : DeviceSurface {
        /** Keeps the catalog's setting values out of logs and copyable representations. */
        override fun toString(): String = "Reconnecting(deviceLabel=$deviceLabel, firmware=$firmware, mode=$mode, " +
            "equalizerGains=$equalizerGains, ldac=$ldac, failure=$failure, revision=$revision, " +
            "catalogEntries=${catalog.size})"
    }

    /** The session ended with a typed cause; the surfaces offer the existing retry action. */
    data class Lost(val deviceLabel: String?, val failure: SessionFailure, val canRetry: Boolean = true) :
        DeviceSurface
}

/** The confirmed public model code the device surfaces may show, or null when no snapshot was confirmed. */
internal val DeviceSurface.deviceLabel: String?
    get() = when (this) {
        is DeviceSurface.Connecting -> deviceLabel
        is DeviceSurface.Ready -> deviceLabel
        is DeviceSurface.Reconnecting -> deviceLabel
        is DeviceSurface.Lost -> deviceLabel
        is DeviceSurface.Inactive -> null
    }

/** The session's LDAC flag for the quick settings tile. */
data class ModularLdacTileState(
    val enabled: Boolean,
    val writable: Boolean,
    val reason: SessionAvailabilityReason?,
    /** The session that published the value; a toggle is bound to it. */
    val sessionToken: ModularSessionToken? = null,
    /** The session revision of the displayed snapshot; the tile writes against exactly it. */
    val snapshotRevision: Long = 0L,
)

/**
 * The tile-facing snapshot of the shared session state.
 *
 * It is updated once per shared revision by the surface presenter, so the tile, notification and widget
 * never hold their own native subscription and never see a revision of a replaced session.
 */
object DeviceTile {
    private val _state = MutableStateFlow<ModularLdacTileState?>(null)
    val state: StateFlow<ModularLdacTileState?> = _state.asStateFlow()

    internal fun update(surface: DeviceSurface, sessionToken: ModularSessionToken?) {
        _state.value = when (surface) {
            is DeviceSurface.Ready -> surface.ldacTileState(sessionToken)

            is DeviceSurface.Reconnecting -> surface.ldac?.let { enabled ->
                ModularLdacTileState(
                    enabled = enabled,
                    writable = false,
                    reason = null,
                    sessionToken = sessionToken,
                    snapshotRevision = surface.revision,
                )
            }

            is DeviceSurface.Connecting,
            is DeviceSurface.Lost,
            is DeviceSurface.Inactive,
            -> null
        }
    }
}

/** Maps one published session revision onto the surface projection. */
internal fun DeviceSessionState.toSurface(): DeviceSurface {
    val surface = view.toSurface()
    return if (awaitingAudioProfile && surface is DeviceSurface.Lost) surface.copy(canRetry = false) else surface
}

internal fun SessionView.toSurface(): DeviceSurface = when (val connection = connection) {
    is SessionConnection.Connecting,
    is SessionConnection.PoweringOff,
    -> DeviceSurface.Connecting(null)

    is SessionConnection.Ready -> connection.snapshot.toReadySurface(writable = true, revision = revision)

    is SessionConnection.ReadOnly ->
        connection.lastConfirmed
            ?.toReadySurface(writable = false, revision = revision)
            ?: DeviceSurface.Connecting(connection.model)

    is SessionConnection.Reconnecting -> DeviceSurface.Reconnecting(
        deviceLabel = connection.lastConfirmed.model,
        firmware = connection.lastConfirmed.firmware,
        mode = connection.lastConfirmed.mode,
        equalizerGains = connection.lastConfirmed.equalizer?.gainsTenths,
        ldac = connection.lastConfirmed.ldac?.enabled,
        failure = connection.failure,
        revision = revision,
        catalog = connection.lastConfirmed.catalog,
    )

    is SessionConnection.Failed ->
        DeviceSurface.Lost(connection.lastConfirmed?.model, connection.failure)

    is SessionConnection.PoweredOff,
    is SessionConnection.Closed,
    -> DeviceSurface.Inactive
}

private fun SessionSnapshot.toReadySurface(writable: Boolean, revision: Long): DeviceSurface.Ready =
    DeviceSurface.Ready(
        deviceLabel = model,
        firmware = firmware,
        mode = mode,
        equalizerGains = equalizer?.gainsTenths,
        ldac = ldac?.enabled,
        ldacAvailability = ldac?.availability,
        writable = writable,
        revision = revision,
        catalog = catalog,
    )

/** The LDAC value, its write admission and a read-only reason, or null when the setting is absent. */
private fun DeviceSurface.Ready.ldacTileState(sessionToken: ModularSessionToken?): ModularLdacTileState? {
    val enabled = ldac ?: return null
    return when (val availability = ldacAvailability ?: return null) {
        is SessionAvailability.Available ->
            ModularLdacTileState(
                enabled = enabled,
                writable = writable,
                reason = null,
                sessionToken = sessionToken,
                snapshotRevision = revision,
            )

        is SessionAvailability.ReadOnly ->
            ModularLdacTileState(
                enabled = enabled,
                writable = false,
                reason = availability.reason,
                sessionToken = sessionToken,
                snapshotRevision = revision,
            )

        is SessionAvailability.Unavailable -> null
    }
}
