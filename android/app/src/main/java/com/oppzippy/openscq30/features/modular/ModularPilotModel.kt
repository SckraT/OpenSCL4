package com.oppzippy.openscq30.features.modular

import com.oppzippy.openscq30.lib.bindings.ModularCommandFailure
import com.oppzippy.openscq30.lib.bindings.ModularConnection
import com.oppzippy.openscq30.lib.bindings.ModularIoStage
import com.oppzippy.openscq30.lib.bindings.ModularModeCycle
import com.oppzippy.openscq30.lib.bindings.ModularReadOnlyReason
import com.oppzippy.openscq30.lib.bindings.ModularRejection
import com.oppzippy.openscq30.lib.bindings.ModularServiceException
import com.oppzippy.openscq30.lib.bindings.ModularSessionFailure
import com.oppzippy.openscq30.lib.bindings.ModularSessionView
import com.oppzippy.openscq30.lib.bindings.ModularSnapshot
import com.oppzippy.openscq30.lib.bindings.ModularSoundMode
import com.oppzippy.openscq30.lib.bindings.ModularTransportFailure
import com.oppzippy.openscq30.lib.bindings.ModularWriteResult

/**
 * Typed pilot state of the modular session, independent of the generated bindings.
 *
 * The bridge already returns typed values; this mapping only turns the binding shapes into the small
 * vocabulary the Compose screen displays, with signed numbers and stable names.
 */
data class ModularPilotView(val revision: Long, val generation: Long, val connection: ModularPilotConnection)

/** Confirmed device snapshot of the modular session. */
data class ModularPilotSnapshot(
    val model: String,
    val firmware: String?,
    val battery: ModularPilotBattery,
    val charging: Boolean?,
    val mode: ModularPilotMode?,
    val modePosition: Int?,
)

/** Battery percentages reported by the device. */
data class ModularPilotBattery(val device: Int?, val left: Int?, val right: Int?, val case: Int?)

/** Sound mode reported by the device. */
enum class ModularPilotMode {
    NORMAL,
    NOISE_CANCELING,
    TRANSPARENCY,
    AIRPLANE_MODE,
}

/** Typed connection state of the modular session. */
sealed interface ModularPilotConnection {
    data object Connecting : ModularPilotConnection

    data class Ready(val snapshot: ModularPilotSnapshot) : ModularPilotConnection

    data class Reconnecting(val lastConfirmed: ModularPilotSnapshot, val failure: ModularPilotFailure) :
        ModularPilotConnection

    data class ReadOnly(
        val reason: ModularPilotReadOnlyReason,
        val model: String?,
        val lastConfirmed: ModularPilotSnapshot?,
    ) : ModularPilotConnection

    data object PoweringOff : ModularPilotConnection

    data object PoweredOff : ModularPilotConnection

    data object Closed : ModularPilotConnection

    data class Failed(val failure: ModularPilotFailure, val lastConfirmed: ModularPilotSnapshot?) :
        ModularPilotConnection
}

/** Why the session is read-only. */
enum class ModularPilotReadOnlyReason {
    UNKNOWN_IDENTITY,
    AMBIGUOUS_MODEL,
    INCOMPATIBLE_STATE,
}

/** Typed session failure without device identifiers or raw frames. */
sealed interface ModularPilotFailure {
    data class Transport(val stage: ModularPilotIoStage, val failure: ModularPilotTransportFailure) :
        ModularPilotFailure

    data class Timeout(val stage: ModularPilotIoStage) : ModularPilotFailure

    data object Encode : ModularPilotFailure

    data object Model : ModularPilotFailure

    data object Closed : ModularPilotFailure
}

/** Stage at which a session I/O operation failed. */
enum class ModularPilotIoStage {
    CONNECT,
    SEND,
    RECEIVE,
    CLOSE,
}

/** Classified transport failure. */
enum class ModularPilotTransportFailure {
    DISCONNECTED,
    CLOSED,
    DEVICE_NOT_FOUND,
    AMBIGUOUS_DEVICE,
    ACCESS_DENIED,
    BUSY,
    UNAVAILABLE,
    IO,
}

/** Result of one accepted sound-mode write. */
sealed interface ModularPilotWriteOutcome {
    data class Applied(val snapshot: ModularPilotSnapshot) : ModularPilotWriteOutcome

    data class AlreadyInState(val snapshot: ModularPilotSnapshot) : ModularPilotWriteOutcome

    data class Accepted(val snapshot: ModularPilotSnapshot) : ModularPilotWriteOutcome

    data class Rejected(val reason: ModularPilotRejection) : ModularPilotWriteOutcome

    data class Failed(val failure: ModularPilotCommandFailure) : ModularPilotWriteOutcome

    data object UnsupportedOutcome : ModularPilotWriteOutcome
}

/** Why the session refused a command before sending it. */
enum class ModularPilotRejection {
    NOT_READY,
    QUEUE_FULL,
    CLOSED,
    READ_ONLY,
    UNSUPPORTED_SETTING,
    UNAVAILABLE_SETTING,
    INVALID_VALUE,
    UNCONFIRMED_ACTION,
    PEER_LIST_UNAVAILABLE,
    PEER_NOT_FOUND,
    EXPIRED_IN_QUEUE,
    UNSUPPORTED_SOUND_MODE,
}

/** Typed failure of an accepted command. */
sealed interface ModularPilotCommandFailure {
    data class Session(val failure: ModularPilotFailure) : ModularPilotCommandFailure

    data class ReadTimeout(val failure: ModularPilotFailure) : ModularPilotCommandFailure

    data object Disconnected : ModularPilotCommandFailure

    data class ConfirmationInterrupted(val failure: ModularPilotFailure) : ModularPilotCommandFailure

    data object Unconfirmed : ModularPilotCommandFailure
}

/** Both writes of the reversible mode cycle. */
data class ModularPilotCycle(val changed: ModularPilotWriteOutcome, val restored: ModularPilotWriteOutcome)

/** Typed lifecycle failure of a pilot operation. */
enum class ModularPilotOperationError {
    ALREADY_OPEN,
    NOT_OPEN,
    NOT_READY,
    RUNTIME_UNAVAILABLE,
    CLOSE_FAILED,
    SOUND_MODE_UNAVAILABLE,
    SOUND_MODE_UNSUPPORTED,
}

internal fun ModularSessionView.toPilotView(): ModularPilotView = ModularPilotView(
    revision = revision.toLong(),
    generation = generation.toLong(),
    connection = connection.toPilotConnection(),
)

internal fun ModularSnapshot.toPilotSnapshot(): ModularPilotSnapshot = ModularPilotSnapshot(
    model = model,
    firmware = firmware,
    battery = ModularPilotBattery(
        device = battery.device,
        left = battery.left,
        right = battery.right,
        case = battery.case,
    ),
    charging = charging,
    mode = mode?.toPilotMode(),
    modePosition = modePosition,
)

internal fun ModularSoundMode.toPilotMode(): ModularPilotMode = when (this) {
    ModularSoundMode.NORMAL -> ModularPilotMode.NORMAL
    ModularSoundMode.NOISE_CANCELING -> ModularPilotMode.NOISE_CANCELING
    ModularSoundMode.TRANSPARENCY -> ModularPilotMode.TRANSPARENCY
    ModularSoundMode.AIRPLANE_MODE -> ModularPilotMode.AIRPLANE_MODE
}

internal fun ModularConnection.toPilotConnection(): ModularPilotConnection = when (this) {
    is ModularConnection.Connecting -> ModularPilotConnection.Connecting

    is ModularConnection.Ready -> ModularPilotConnection.Ready(snapshot.toPilotSnapshot())

    is ModularConnection.Reconnecting -> ModularPilotConnection.Reconnecting(
        lastConfirmed = lastConfirmed.toPilotSnapshot(),
        failure = failure.toPilotFailure(),
    )

    is ModularConnection.ReadOnly -> ModularPilotConnection.ReadOnly(
        reason = reason.toPilotReadOnlyReason(),
        model = model,
        lastConfirmed = lastConfirmed?.toPilotSnapshot(),
    )

    is ModularConnection.PoweringOff -> ModularPilotConnection.PoweringOff

    is ModularConnection.PoweredOff -> ModularPilotConnection.PoweredOff

    is ModularConnection.Closed -> ModularPilotConnection.Closed

    is ModularConnection.Failed -> ModularPilotConnection.Failed(
        failure = failure.toPilotFailure(),
        lastConfirmed = lastConfirmed?.toPilotSnapshot(),
    )
}

internal fun ModularReadOnlyReason.toPilotReadOnlyReason(): ModularPilotReadOnlyReason = when (this) {
    ModularReadOnlyReason.UNKNOWN_IDENTITY -> ModularPilotReadOnlyReason.UNKNOWN_IDENTITY
    ModularReadOnlyReason.AMBIGUOUS_MODEL -> ModularPilotReadOnlyReason.AMBIGUOUS_MODEL
    ModularReadOnlyReason.INCOMPATIBLE_STATE -> ModularPilotReadOnlyReason.INCOMPATIBLE_STATE
}

internal fun ModularSessionFailure.toPilotFailure(): ModularPilotFailure = when (this) {
    is ModularSessionFailure.Transport -> ModularPilotFailure.Transport(
        stage = stage.toPilotStage(),
        failure = failure.toPilotTransportFailure(),
    )

    is ModularSessionFailure.Timeout -> ModularPilotFailure.Timeout(stage.toPilotStage())

    is ModularSessionFailure.Encode -> ModularPilotFailure.Encode

    is ModularSessionFailure.Model -> ModularPilotFailure.Model

    is ModularSessionFailure.Closed -> ModularPilotFailure.Closed
}

internal fun ModularIoStage.toPilotStage(): ModularPilotIoStage = when (this) {
    ModularIoStage.CONNECT -> ModularPilotIoStage.CONNECT
    ModularIoStage.SEND -> ModularPilotIoStage.SEND
    ModularIoStage.RECEIVE -> ModularPilotIoStage.RECEIVE
    ModularIoStage.CLOSE -> ModularPilotIoStage.CLOSE
}

internal fun ModularTransportFailure.toPilotTransportFailure(): ModularPilotTransportFailure = when (this) {
    ModularTransportFailure.DISCONNECTED -> ModularPilotTransportFailure.DISCONNECTED
    ModularTransportFailure.CLOSED -> ModularPilotTransportFailure.CLOSED
    ModularTransportFailure.DEVICE_NOT_FOUND -> ModularPilotTransportFailure.DEVICE_NOT_FOUND
    ModularTransportFailure.AMBIGUOUS_DEVICE -> ModularPilotTransportFailure.AMBIGUOUS_DEVICE
    ModularTransportFailure.ACCESS_DENIED -> ModularPilotTransportFailure.ACCESS_DENIED
    ModularTransportFailure.BUSY -> ModularPilotTransportFailure.BUSY
    ModularTransportFailure.UNAVAILABLE -> ModularPilotTransportFailure.UNAVAILABLE
    ModularTransportFailure.IO -> ModularPilotTransportFailure.IO
}

internal fun ModularModeCycle.toPilotCycle(): ModularPilotCycle = ModularPilotCycle(
    changed = changed.toPilotWriteOutcome(),
    restored = restored.toPilotWriteOutcome(),
)

internal fun ModularWriteResult.toPilotWriteOutcome(): ModularPilotWriteOutcome = when (this) {
    is ModularWriteResult.Applied -> ModularPilotWriteOutcome.Applied(snapshot.toPilotSnapshot())

    is ModularWriteResult.AlreadyInState -> ModularPilotWriteOutcome.AlreadyInState(
        snapshot.toPilotSnapshot(),
    )

    is ModularWriteResult.Accepted -> ModularPilotWriteOutcome.Accepted(snapshot.toPilotSnapshot())

    is ModularWriteResult.Rejected -> ModularPilotWriteOutcome.Rejected(reason.toPilotRejection())

    is ModularWriteResult.Failed -> ModularPilotWriteOutcome.Failed(failure.toPilotCommandFailure())

    is ModularWriteResult.UnsupportedOutcome -> ModularPilotWriteOutcome.UnsupportedOutcome
}

internal fun ModularRejection.toPilotRejection(): ModularPilotRejection = when (this) {
    ModularRejection.NOT_READY -> ModularPilotRejection.NOT_READY
    ModularRejection.QUEUE_FULL -> ModularPilotRejection.QUEUE_FULL
    ModularRejection.CLOSED -> ModularPilotRejection.CLOSED
    ModularRejection.READ_ONLY -> ModularPilotRejection.READ_ONLY
    ModularRejection.UNSUPPORTED_SETTING -> ModularPilotRejection.UNSUPPORTED_SETTING
    ModularRejection.UNAVAILABLE_SETTING -> ModularPilotRejection.UNAVAILABLE_SETTING
    ModularRejection.INVALID_VALUE -> ModularPilotRejection.INVALID_VALUE
    ModularRejection.UNCONFIRMED_ACTION -> ModularPilotRejection.UNCONFIRMED_ACTION
    ModularRejection.PEER_LIST_UNAVAILABLE -> ModularPilotRejection.PEER_LIST_UNAVAILABLE
    ModularRejection.PEER_NOT_FOUND -> ModularPilotRejection.PEER_NOT_FOUND
    ModularRejection.EXPIRED_IN_QUEUE -> ModularPilotRejection.EXPIRED_IN_QUEUE
    ModularRejection.UNSUPPORTED_SOUND_MODE -> ModularPilotRejection.UNSUPPORTED_SOUND_MODE
}

internal fun ModularCommandFailure.toPilotCommandFailure(): ModularPilotCommandFailure = when (this) {
    is ModularCommandFailure.Session -> ModularPilotCommandFailure.Session(failure.toPilotFailure())

    is ModularCommandFailure.ReadTimeout -> ModularPilotCommandFailure.ReadTimeout(
        failure.toPilotFailure(),
    )

    is ModularCommandFailure.Disconnected -> ModularPilotCommandFailure.Disconnected

    is ModularCommandFailure.ConfirmationInterrupted ->
        ModularPilotCommandFailure.ConfirmationInterrupted(failure.toPilotFailure())

    is ModularCommandFailure.Unconfirmed -> ModularPilotCommandFailure.Unconfirmed
}

/** Maps a typed bridge lifecycle failure onto the pilot vocabulary. */
internal fun ModularServiceException.toPilotOperationError(): ModularPilotOperationError = when (this) {
    is ModularServiceException.AlreadyOpen -> ModularPilotOperationError.ALREADY_OPEN

    is ModularServiceException.NotOpen -> ModularPilotOperationError.NOT_OPEN

    is ModularServiceException.NotReady -> ModularPilotOperationError.NOT_READY

    is ModularServiceException.RuntimeUnavailable -> ModularPilotOperationError.RUNTIME_UNAVAILABLE

    is ModularServiceException.CloseFailed -> ModularPilotOperationError.CLOSE_FAILED

    is ModularServiceException.SoundModeUnavailable ->
        ModularPilotOperationError.SOUND_MODE_UNAVAILABLE

    is ModularServiceException.SoundModeUnsupported ->
        ModularPilotOperationError.SOUND_MODE_UNSUPPORTED
}
