package com.oppzippy.openscq30.features.modular

import java.util.UUID
import kotlinx.coroutines.withTimeoutOrNull

/** An explicit action a system surface offers for the device session. */
enum class ModularPilotAction {
    DISCONNECT,
    RETRY,
}

/**
 * One action addressed to a published surface revision.
 *
 * The request carries the surface sequence and session it was built from plus the identity of the process
 * that built it. A notification or widget left over from a replaced session, or from a previous process,
 * therefore cannot act on the current session, and the coordinator re-checks the revision when it takes the
 * action off its queue.
 */
data class ModularPilotActionRequest(
    val action: ModularPilotAction,
    val sequence: Long,
    val processId: String,
    val sessionGeneration: Long? = null,
) {
    /**
     * The identity of the intent that carries this request.
     *
     * PendingIntent equality ignores extras, so a request of a replaced revision needs its own data URI to
     * stay a distinct intent instead of inheriting the extras of the newer one.
     */
    fun identityKey(): String =
        "openscl4://modular-pilot/action/${action.name}/$sequence/$processId/${sessionGeneration ?: "none"}"

    companion object {
        const val EXTRA_ACTION = "com.oppzippy.openscq30.modular.extra.ACTION"
        const val EXTRA_SEQUENCE = "com.oppzippy.openscq30.modular.extra.SEQUENCE"
        const val EXTRA_PROCESS_ID = "com.oppzippy.openscq30.modular.extra.PROCESS_ID"
        const val EXTRA_SESSION_GENERATION = "com.oppzippy.openscq30.modular.extra.SESSION_GENERATION"

        const val ACTION_DISCONNECT_NAME = "DISCONNECT"
        const val ACTION_RETRY_NAME = "RETRY"

        /** The sentinel for a request without a session (a lost session retry). */
        const val NO_SESSION_GENERATION = Long.MIN_VALUE

        /** Parses the intent contract; an unknown action or a missing identity is not a request. */
        fun fromExtras(
            action: String?,
            sequence: Long?,
            processId: String?,
            sessionGeneration: Long? = null,
        ): ModularPilotActionRequest? {
            val parsed = when (action) {
                ACTION_DISCONNECT_NAME -> ModularPilotAction.DISCONNECT
                ACTION_RETRY_NAME -> ModularPilotAction.RETRY
                else -> return null
            }
            return ModularPilotActionRequest(
                action = parsed,
                sequence = sequence ?: return null,
                processId = processId ?: return null,
                sessionGeneration = sessionGeneration?.takeUnless { it == NO_SESSION_GENERATION },
            )
        }
    }
}

/** The identity of the current process, so an action of a previous process is ignored. */
object ModularPilotProcess {
    val id: String = UUID.randomUUID().toString()
}

/**
 * Decides and runs one surface action.
 *
 * The action is accepted only when it was built for the current published revision of this process; an
 * action of a replaced session or of a previous process is ignored. The action runs inside the Android
 * broadcast budget, so a slow disconnect cannot keep the receiver alive indefinitely. The coordinator
 * receives the request itself and re-checks the revision when it processes the queued action.
 */
internal class ModularPilotActionHandler(
    private val currentSequence: () -> Long,
    private val processId: String,
    private val disconnect: suspend (ModularPilotActionRequest) -> Unit,
    private val retry: suspend (ModularPilotActionRequest) -> Unit,
    private val timeoutMillis: Long = ACTION_BUDGET_MILLIS,
) {
    sealed interface Result {
        data object Accepted : Result

        data class Ignored(val reason: Reason) : Result

        data object TimedOut : Result
    }

    enum class Reason {
        /** The request came from another process. */
        PROCESS,

        /** A newer or replaced session published after the request was built. */
        STALE_REVISION,
    }

    suspend fun handle(request: ModularPilotActionRequest): Result {
        if (request.processId != processId) {
            return Result.Ignored(Reason.PROCESS)
        }
        if (request.sequence != currentSequence()) {
            return Result.Ignored(Reason.STALE_REVISION)
        }
        val completed = withTimeoutOrNull(timeoutMillis) {
            when (request.action) {
                ModularPilotAction.DISCONNECT -> disconnect(request)
                ModularPilotAction.RETRY -> retry(request)
            }
            true
        }
        return if (completed == true) Result.Accepted else Result.TimedOut
    }

    companion object {
        /** The time an explicit action may spend inside the broadcast receiver. */
        const val ACTION_BUDGET_MILLIS = 5_000L
    }
}
