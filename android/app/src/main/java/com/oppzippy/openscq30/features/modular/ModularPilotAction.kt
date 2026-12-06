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
 * The request carries the surface sequence it was built from and the identity of the process that built
 * it. A notification or widget left over from a replaced session, or from a previous process, therefore
 * cannot act on the current session.
 */
data class ModularPilotActionRequest(val action: ModularPilotAction, val sequence: Long, val processId: String) {
    companion object {
        const val EXTRA_ACTION = "com.oppzippy.openscq30.modular.extra.ACTION"
        const val EXTRA_SEQUENCE = "com.oppzippy.openscq30.modular.extra.SEQUENCE"
        const val EXTRA_PROCESS_ID = "com.oppzippy.openscq30.modular.extra.PROCESS_ID"

        /** Parses the intent contract; an unknown action is not a request. */
        fun fromExtras(action: String?, sequence: Long?, processId: String?): ModularPilotActionRequest? {
            val parsed = when (action) {
                ACTION_DISCONNECT_NAME -> ModularPilotAction.DISCONNECT
                ACTION_RETRY_NAME -> ModularPilotAction.RETRY
                else -> return null
            }
            return ModularPilotActionRequest(
                action = parsed,
                sequence = sequence ?: return null,
                processId = processId ?: return null,
            )
        }

        const val ACTION_DISCONNECT_NAME = "DISCONNECT"
        const val ACTION_RETRY_NAME = "RETRY"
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
 * broadcast budget, so a slow disconnect cannot keep the receiver alive indefinitely.
 */
internal class ModularPilotActionHandler(
    private val currentSequence: () -> Long,
    private val processId: String,
    private val disconnect: suspend () -> Unit,
    private val retry: suspend () -> Unit,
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
                ModularPilotAction.DISCONNECT -> disconnect()
                ModularPilotAction.RETRY -> retry()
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
