package io.github.sckrat.openscl4.features.modular

import io.github.sckrat.openscl4.android.DiagnosticsLog
import io.github.sckrat.openscl4.lib.bindings.ModularConnection
import io.github.sckrat.openscl4.lib.bindings.ModularSessionFailure

/** Typed session stage and cause as one diagnostic value; no snapshot, model or address is carried. */
internal data class SessionStageObservation(val stage: String, val cause: String? = null)

internal fun ModularConnection.toStageObservation(): SessionStageObservation = when (this) {
    is ModularConnection.Connecting -> SessionStageObservation("connecting")
    is ModularConnection.Ready -> SessionStageObservation("ready")
    is ModularConnection.Reconnecting -> SessionStageObservation("reconnecting", failure.diagnosticsCause())
    is ModularConnection.ReadOnly -> SessionStageObservation("read_only", reason.name)
    is ModularConnection.PoweringOff -> SessionStageObservation("powering_off")
    is ModularConnection.PoweredOff -> SessionStageObservation("powered_off")
    is ModularConnection.Closed -> SessionStageObservation("closed")
    is ModularConnection.Failed -> SessionStageObservation("failed", failure.diagnosticsCause())
}

private fun ModularSessionFailure.diagnosticsCause(): String = when (this) {
    is ModularSessionFailure.Transport -> "transport(stage=${stage.name},failure=${failure.name})"
    is ModularSessionFailure.Timeout -> "timeout(stage=${stage.name})"
    is ModularSessionFailure.Encode -> "encode"
    is ModularSessionFailure.Model -> "model"
    is ModularSessionFailure.Closed -> "closed"
}

/** Writes stage transitions and attempt events without device identifiers. */
internal object ModularSessionDiagnostics {
    private const val TAG = "ModularSession"

    fun stage(observation: SessionStageObservation) {
        val cause = observation.cause?.let { " cause=$it" }.orEmpty()
        DiagnosticsLog.info(TAG, "session stage=${observation.stage}$cause")
    }

    fun attemptStarted(attempt: Long) {
        DiagnosticsLog.info(TAG, "session attempt started attempt=$attempt")
    }

    fun attemptFailed(attempt: Long, failure: ModularSessionFailure) {
        DiagnosticsLog.info(
            TAG,
            "session attempt failed attempt=$attempt cause=${failure.diagnosticsCause()}",
        )
    }

    fun attemptTimedOut(attempt: Long) {
        DiagnosticsLog.info(TAG, "session attempt timed out attempt=$attempt")
    }

    fun recoveryWindowExpired(attempt: Long) {
        DiagnosticsLog.info(TAG, "session recovery window expired attempt=$attempt")
    }
}
