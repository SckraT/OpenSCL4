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

    /**
     * The legacy device service owns the device surfaces.
     *
     * The pilot surfaces stay quiet and the tile keeps the legacy value, so both paths cannot show two
     * notifications or overwrite each other's widget state while they coexist before #278/#279.
     */
    data object Suppressed : ModularPilotSurface

    /** The session is opening; [deviceLabel] is the last known public model code. */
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
        /** The session revision that confirmed these values; actions write against exactly it. */
        val revision: Long = 0L,
        /** The shared catalog of the same confirmed revision; surfaces derive configured values from it. */
        val catalog: List<ModularPilotCatalogEntry> = emptyList(),
    ) : ModularPilotSurface {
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
        val mode: ModularPilotMode?,
        val equalizerGains: List<Int>?,
        val ldac: Boolean?,
        val failure: ModularPilotFailure,
        /** The revision of the last confirmed snapshot; writes stay closed until a fresh Ready revision. */
        val revision: Long = 0L,
        /** The shared catalog of the last confirmed snapshot, shown read-only through recovery. */
        val catalog: List<ModularPilotCatalogEntry> = emptyList(),
    ) : ModularPilotSurface {
        /** Keeps the catalog's setting values out of logs and copyable representations. */
        override fun toString(): String = "Reconnecting(deviceLabel=$deviceLabel, firmware=$firmware, mode=$mode, " +
            "equalizerGains=$equalizerGains, ldac=$ldac, failure=$failure, revision=$revision, " +
            "catalogEntries=${catalog.size})"
    }

    /** The session ended with a typed cause; the surfaces offer the existing retry action. */
    data class Lost(val deviceLabel: String?, val failure: ModularPilotFailure, val canRetry: Boolean = true) :
        ModularPilotSurface
}

/** The confirmed public model code the device surfaces may show, or null when no snapshot was confirmed. */
internal val ModularPilotSurface.deviceLabel: String?
    get() = when (this) {
        is ModularPilotSurface.Connecting -> deviceLabel

        is ModularPilotSurface.Ready -> deviceLabel

        is ModularPilotSurface.Reconnecting -> deviceLabel

        is ModularPilotSurface.Lost -> deviceLabel

        is ModularPilotSurface.Inactive,
        is ModularPilotSurface.Suppressed,
        -> null
    }

/** The modular pilot's LDAC flag for the quick settings tile. */
data class ModularLdacTileState(
    val enabled: Boolean,
    val writable: Boolean,
    val reason: ModularPilotAvailabilityReason?,
    /** The session that published the value; a toggle is bound to it. */
    val sessionToken: ModularSessionToken? = null,
    /** The session revision of the displayed snapshot; the tile writes against exactly it. */
    val viewRevision: Long = 0L,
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

    internal fun update(surface: ModularPilotSurface, sessionToken: ModularSessionToken?) {
        _state.value = when (surface) {
            is ModularPilotSurface.Ready -> surface.ldacTileState(sessionToken)

            is ModularPilotSurface.Reconnecting -> surface.ldac?.let { enabled ->
                ModularLdacTileState(
                    enabled = enabled,
                    writable = false,
                    reason = null,
                    sessionToken = sessionToken,
                    viewRevision = surface.revision,
                )
            }

            is ModularPilotSurface.Connecting,
            is ModularPilotSurface.Lost,
            is ModularPilotSurface.Inactive,
            is ModularPilotSurface.Suppressed,
            -> null
        }
    }
}

/** Maps one published pilot revision onto the surface projection. */
internal fun ModularPilotState.toSurface(): ModularPilotSurface {
    val surface = view.toSurface()
    return if (awaitingAudioProfile && surface is ModularPilotSurface.Lost) surface.copy(canRetry = false) else surface
}

internal fun ModularPilotView.toSurface(): ModularPilotSurface = when (val connection = connection) {
    is ModularPilotConnection.Connecting,
    is ModularPilotConnection.PoweringOff,
    -> ModularPilotSurface.Connecting(null)

    is ModularPilotConnection.Ready -> connection.snapshot.toReadySurface(writable = true, revision = revision)

    is ModularPilotConnection.ReadOnly ->
        connection.lastConfirmed
            ?.toReadySurface(writable = false, revision = revision)
            ?: ModularPilotSurface.Connecting(connection.model)

    is ModularPilotConnection.Reconnecting -> ModularPilotSurface.Reconnecting(
        deviceLabel = connection.lastConfirmed.model,
        firmware = connection.lastConfirmed.firmware,
        mode = connection.lastConfirmed.mode,
        equalizerGains = connection.lastConfirmed.equalizer?.gainsTenths,
        ldac = connection.lastConfirmed.ldac?.enabled,
        failure = connection.failure,
        revision = revision,
        catalog = connection.lastConfirmed.catalog,
    )

    is ModularPilotConnection.Failed ->
        ModularPilotSurface.Lost(connection.lastConfirmed?.model, connection.failure)

    is ModularPilotConnection.PoweredOff,
    is ModularPilotConnection.Closed,
    -> ModularPilotSurface.Inactive
}

private fun ModularPilotSnapshot.toReadySurface(writable: Boolean, revision: Long): ModularPilotSurface.Ready =
    ModularPilotSurface.Ready(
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
private fun ModularPilotSurface.Ready.ldacTileState(sessionToken: ModularSessionToken?): ModularLdacTileState? {
    val enabled = ldac ?: return null
    return when (val availability = ldacAvailability ?: return null) {
        is ModularPilotAvailability.Available ->
            ModularLdacTileState(
                enabled = enabled,
                writable = writable,
                reason = null,
                sessionToken = sessionToken,
                viewRevision = revision,
            )

        is ModularPilotAvailability.ReadOnly ->
            ModularLdacTileState(
                enabled = enabled,
                writable = false,
                reason = availability.reason,
                sessionToken = sessionToken,
                viewRevision = revision,
            )

        is ModularPilotAvailability.Unavailable -> null
    }
}
