package com.oppzippy.openscq30.features.modular

import com.oppzippy.openscq30.lib.wrapper.Value
import java.net.URLEncoder
import java.util.UUID
import kotlinx.coroutines.withTimeoutOrNull

/** An explicit action a system surface offers for the device session. */
enum class ModularPilotAction {
    DISCONNECT,
    RETRY,
    QUICK_PRESET,
    SET_SETTING,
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
    /** The session revision the surface displayed; a write or preset action is bound to exactly it. */
    val viewRevision: Long? = null,
    /** The setting and value of a widget write action. */
    val settingId: String? = null,
    val value: Value? = null,
    /** The model, name and stored revision of a notification quick preset action. */
    val presetModel: String? = null,
    val presetName: String? = null,
    val presetRevision: Long? = null,
) {
    /**
     * The identity of the intent that carries this request.
     *
     * PendingIntent equality ignores extras, so a request of a replaced revision needs its own data URI to
     * stay a distinct intent instead of inheriting the extras of the newer one.
     */
    fun identityKey(): String = buildString {
        append("openscl4://modular-pilot/action/${action.name}/$sequence/$processId/")
        append("${sessionGeneration ?: "none"}/${viewRevision ?: "none"}")
        if (settingId != null) {
            append("/setting/${URLEncoder.encode(settingId, "UTF-8")}/${value?.hashCode() ?: 0}")
        }
        if (presetName != null) {
            append("/preset/${URLEncoder.encode(presetModel.orEmpty(), "UTF-8")}/")
            append(URLEncoder.encode(presetName, "UTF-8"))
            append("/${presetRevision ?: "none"}")
        }
    }

    /** A request missing the fields its action needs cannot be executed. */
    fun isComplete(): Boolean = when (action) {
        ModularPilotAction.QUICK_PRESET ->
            sessionGeneration != null && viewRevision != null && presetModel != null &&
                presetName != null && presetRevision != null

        ModularPilotAction.SET_SETTING ->
            sessionGeneration != null && viewRevision != null && settingId != null && value != null

        ModularPilotAction.DISCONNECT,
        ModularPilotAction.RETRY,
        -> true
    }

    companion object {
        const val EXTRA_ACTION = "com.oppzippy.openscq30.modular.extra.ACTION"
        const val EXTRA_SEQUENCE = "com.oppzippy.openscq30.modular.extra.SEQUENCE"
        const val EXTRA_PROCESS_ID = "com.oppzippy.openscq30.modular.extra.PROCESS_ID"
        const val EXTRA_SESSION_GENERATION = "com.oppzippy.openscq30.modular.extra.SESSION_GENERATION"
        const val EXTRA_VIEW_REVISION = "com.oppzippy.openscq30.modular.extra.VIEW_REVISION"
        const val EXTRA_SETTING_ID = "com.oppzippy.openscq30.modular.extra.SETTING_ID"
        const val EXTRA_SETTING_VALUE = "com.oppzippy.openscq30.modular.extra.SETTING_VALUE"
        const val EXTRA_PRESET_MODEL = "com.oppzippy.openscq30.modular.extra.PRESET_MODEL"
        const val EXTRA_PRESET_NAME = "com.oppzippy.openscq30.modular.extra.PRESET_NAME"
        const val EXTRA_PRESET_REVISION = "com.oppzippy.openscq30.modular.extra.PRESET_REVISION"

        const val ACTION_DISCONNECT_NAME = "DISCONNECT"
        const val ACTION_RETRY_NAME = "RETRY"
        const val ACTION_QUICK_PRESET_NAME = "QUICK_PRESET"
        const val ACTION_SET_SETTING_NAME = "SET_SETTING"

        /** The sentinel for a request without a session (a lost session retry). */
        const val NO_SESSION_GENERATION = Long.MIN_VALUE

        /** Parses the intent contract; an unknown action or a missing identity is not a request. */
        fun fromExtras(
            action: String?,
            sequence: Long?,
            processId: String?,
            sessionGeneration: Long? = null,
            viewRevision: Long? = null,
            settingId: String? = null,
            value: Value? = null,
            presetModel: String? = null,
            presetName: String? = null,
            presetRevision: Long? = null,
        ): ModularPilotActionRequest? {
            val parsed = when (action) {
                ACTION_DISCONNECT_NAME -> ModularPilotAction.DISCONNECT
                ACTION_RETRY_NAME -> ModularPilotAction.RETRY
                ACTION_QUICK_PRESET_NAME -> ModularPilotAction.QUICK_PRESET
                ACTION_SET_SETTING_NAME -> ModularPilotAction.SET_SETTING
                else -> return null
            }
            val request = ModularPilotActionRequest(
                action = parsed,
                sequence = sequence ?: return null,
                processId = processId ?: return null,
                sessionGeneration = sessionGeneration?.takeUnless { it == NO_SESSION_GENERATION },
                viewRevision = viewRevision,
                settingId = settingId,
                value = value,
                presetModel = presetModel,
                presetName = presetName,
                presetRevision = presetRevision?.takeUnless { it == NO_SESSION_GENERATION },
            )
            return request.takeIf { it.isComplete() }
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
    private val quickPreset: suspend (ModularPilotActionRequest) -> Unit = {},
    private val setSetting: suspend (ModularPilotActionRequest) -> Unit = {},
    /** The revision of the displayed snapshot, when the caller has one to compare. */
    private val currentViewRevision: (() -> Long)? = null,
    /** The generation of the session that currently owns the displayed state, when known. */
    private val currentSessionGeneration: (() -> Long?)? = null,
    /** Whether the phone-link gate of the displayed surfaces forbids write and preset actions now. */
    private val writesBlocked: (suspend () -> Boolean)? = null,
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

        /** The request names another session generation than the one that owns the state. */
        STALE_SESSION,

        /** The phone link is gone or needs a fresh synchronization before a write may run. */
        PHONE_LINK,
    }

    suspend fun handle(request: ModularPilotActionRequest): Result {
        if (request.processId != processId) {
            return Result.Ignored(Reason.PROCESS)
        }
        if (request.sequence != currentSequence()) {
            return Result.Ignored(Reason.STALE_REVISION)
        }
        if (request.viewRevision != null && currentViewRevision != null &&
            request.viewRevision != currentViewRevision()
        ) {
            return Result.Ignored(Reason.STALE_REVISION)
        }
        if (request.sessionGeneration != null && currentSessionGeneration != null &&
            request.sessionGeneration != currentSessionGeneration()
        ) {
            return Result.Ignored(Reason.STALE_SESSION)
        }
        // The phone-link check runs inside the same broadcast budget as the action itself: a slow gate
        // read (for example a presenter lock held during a surface publication) must not keep the
        // receiver alive past its budget.
        val isWrite = request.action == ModularPilotAction.QUICK_PRESET ||
            request.action == ModularPilotAction.SET_SETTING
        var blocked = false
        val completed = withTimeoutOrNull(timeoutMillis) {
            if (isWrite && writesBlocked?.invoke() == true) {
                blocked = true
            } else {
                when (request.action) {
                    ModularPilotAction.DISCONNECT -> disconnect(request)
                    ModularPilotAction.RETRY -> retry(request)
                    ModularPilotAction.QUICK_PRESET -> quickPreset(request)
                    ModularPilotAction.SET_SETTING -> setSetting(request)
                }
            }
            true
        }
        if (blocked) {
            return Result.Ignored(Reason.PHONE_LINK)
        }
        return if (completed == true) Result.Accepted else Result.TimedOut
    }

    companion object {
        /** The time an explicit action may spend inside the broadcast receiver. */
        const val ACTION_BUDGET_MILLIS = 5_000L
    }
}
