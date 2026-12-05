package com.oppzippy.openscq30.features.modular

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * What the pilot's system surfaces show, derived from the one shared pilot state flow.
 *
 * The projection never carries a Bluetooth address, a serial number or a peer name: the modular boundary
 * redacts them, and [deviceLabel] falls back to the public model code (or the localized fallback name the
 * surface chooses) when the model is not known.
 */
sealed interface ModularPilotSurface {
    /** No active session; the surfaces show their inactive state. */
    data object Inactive : ModularPilotSurface

    /** The session is opening or reopening; [deviceLabel] is the last known public model code. */
    data class Connecting(val deviceLabel: String?) : ModularPilotSurface

    /** The session is ready; [writable] is false for a read-only identity with a retained snapshot. */
    data class Ready(
        val deviceLabel: String?,
        val firmware: String?,
        val mode: ModularPilotMode?,
        val equalizerGains: List<Int>?,
        val ldac: Boolean?,
        val ldacAvailability: ModularPilotAvailability?,
        val writable: Boolean,
    ) : ModularPilotSurface

    /** The session is recovering inside the coordinator's window; the last confirmed values are retained. */
    data class Reconnecting(val deviceLabel: String?, val mode: ModularPilotMode?, val ldac: Boolean?) :
        ModularPilotSurface

    /** The session ended with a typed cause; the surfaces offer the existing retry action. */
    data class Lost(val deviceLabel: String?) : ModularPilotSurface
}

/** The modular pilot's LDAC flag for the quick settings tile. */
data class ModularLdacTileState(
    val enabled: Boolean,
    val writable: Boolean,
    val reason: ModularPilotAvailabilityReason?,
)

/**
 * The tile-facing snapshot of the shared pilot state.
 *
 * It is updated once per shared revision by the surface presenter, so the tile, notification and widget
 * never hold their own native subscription and never see a revision of a replaced session.
 */
object ModularPilotTile {
    private val _state = MutableStateFlow<ModularLdacTileState?>(null)
    val state: StateFlow<ModularLdacTileState?> = _state.asStateFlow()

    internal fun update(surface: ModularPilotSurface) {
        _state.value = when (surface) {
            is ModularPilotSurface.Ready -> surface.ldacAvailability()?.let { (enabled, writable, reason) ->
                ModularLdacTileState(enabled = enabled, writable = writable, reason = reason)
            }

            is ModularPilotSurface.Reconnecting -> surface.ldac?.let { enabled ->
                ModularLdacTileState(enabled = enabled, writable = false, reason = null)
            }

            is ModularPilotSurface.Connecting,
            is ModularPilotSurface.Lost,
            is ModularPilotSurface.Inactive,
            -> null
        }
    }
}

/** Maps one published pilot revision onto the surface projection. */
internal fun ModularPilotView.toSurface(): ModularPilotSurface = when (val connection = connection) {
    is ModularPilotConnection.Connecting,
    is ModularPilotConnection.PoweringOff,
    -> ModularPilotSurface.Connecting(null)

    is ModularPilotConnection.Ready -> connection.snapshot.toReadySurface(writable = true)

    is ModularPilotConnection.ReadOnly ->
        connection.lastConfirmed
            ?.toReadySurface(writable = false)
            ?: ModularPilotSurface.Ready(
                deviceLabel = connection.model,
                firmware = null,
                mode = null,
                equalizerGains = null,
                ldac = null,
                ldacAvailability = null,
                writable = false,
            )

    is ModularPilotConnection.Reconnecting -> ModularPilotSurface.Reconnecting(
        deviceLabel = connection.lastConfirmed.model,
        mode = connection.lastConfirmed.mode,
        ldac = connection.lastConfirmed.ldac?.enabled,
    )

    is ModularPilotConnection.Failed -> ModularPilotSurface.Lost(connection.lastConfirmed?.model)

    is ModularPilotConnection.PoweredOff,
    is ModularPilotConnection.Closed,
    -> ModularPilotSurface.Inactive
}

private fun ModularPilotSnapshot.toReadySurface(writable: Boolean): ModularPilotSurface.Ready =
    ModularPilotSurface.Ready(
        deviceLabel = model,
        firmware = firmware,
        mode = mode,
        equalizerGains = equalizer?.gainsTenths,
        ldac = ldac?.enabled,
        ldacAvailability = ldac?.availability,
        writable = writable,
    )

/** The LDAC value, its write admission and a read-only reason, or null when the setting is absent. */
private fun ModularPilotSurface.Ready.ldacAvailability(): Triple<Boolean, Boolean, ModularPilotAvailabilityReason?>? {
    val enabled = ldac ?: return null
    return when (val availability = ldacAvailability ?: return null) {
        is ModularPilotAvailability.Available -> Triple(enabled, writable, null)
        is ModularPilotAvailability.ReadOnly -> Triple(enabled, false, availability.reason)
        is ModularPilotAvailability.Unavailable -> null
    }
}
