package io.github.sckrat.openscl4.features.modular

import io.github.sckrat.openscl4.lib.wrapper.Value
import java.net.URLEncoder
import java.security.MessageDigest
import java.util.UUID
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.json.Json

/** An explicit action a system surface offers for the device session. */
enum class DeviceAction {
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
data class DeviceActionRequest(
    val action: DeviceAction,
    val sequence: Long,
    val processId: String,
    /** The Kotlin session token identifier, independent of the connection generation. */
    val openId: Long? = null,
    /** The session revision the surface displayed; a write or preset action is bound to exactly it. */
    val snapshotRevision: Long? = null,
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
        append("$URI_PREFIX${action.name}/$sequence/$processId/")
        append("${openId ?: "none"}/${snapshotRevision ?: "none"}")
        if (settingId != null) {
            append("/setting/${URLEncoder.encode(settingId, "UTF-8")}/")
            // Hash the typed value. Java hashCode can alias different settings (e.g. "Aa" and "BB").
            // Keep the raw value out of the system-visible URI.
            val encoded = Json.encodeToString<Value?>(value)
            append(MessageDigest.getInstance("SHA-256").digest(encoded.toByteArray()).toHexString())
        }
        if (presetName != null) {
            append("/preset/${URLEncoder.encode(presetModel.orEmpty(), "UTF-8")}/")
            append(URLEncoder.encode(presetName, "UTF-8"))
            append("/${presetRevision ?: "none"}")
        }
    }

    /** A request missing the fields its action needs cannot be executed. */
    fun isComplete(): Boolean = when (action) {
        DeviceAction.QUICK_PRESET ->
            openId != null && snapshotRevision != null && presetModel != null &&
                presetName != null && presetRevision != null

        DeviceAction.SET_SETTING ->
            openId != null && snapshotRevision != null && settingId != null && value != null

        DeviceAction.DISCONNECT,
        DeviceAction.RETRY,
        -> true
    }

    companion object {
        const val URI_PREFIX = "openscl4://device-action/v1/"
        private const val EXTRA_PREFIX = "io.github.sckrat.openscl4.device_action.extra"

        const val EXTRA_ACTION = "$EXTRA_PREFIX.ACTION"
        const val EXTRA_SEQUENCE = "$EXTRA_PREFIX.SEQUENCE"
        const val EXTRA_PROCESS_ID = "$EXTRA_PREFIX.PROCESS_ID"
        const val EXTRA_OPEN_ID = "$EXTRA_PREFIX.OPEN_ID"
        const val EXTRA_SNAPSHOT_REVISION = "$EXTRA_PREFIX.SNAPSHOT_REVISION"
        const val EXTRA_SETTING_ID = "$EXTRA_PREFIX.SETTING_ID"
        const val EXTRA_SETTING_VALUE = "$EXTRA_PREFIX.SETTING_VALUE"
        const val EXTRA_PRESET_MODEL = "$EXTRA_PREFIX.PRESET_MODEL"
        const val EXTRA_PRESET_NAME = "$EXTRA_PREFIX.PRESET_NAME"
        const val EXTRA_PRESET_REVISION = "$EXTRA_PREFIX.PRESET_REVISION"

        const val ACTION_DISCONNECT_NAME = "DISCONNECT"
        const val ACTION_RETRY_NAME = "RETRY"
        const val ACTION_QUICK_PRESET_NAME = "QUICK_PRESET"
        const val ACTION_SET_SETTING_NAME = "SET_SETTING"

        /** Sentinel for absent numeric extras, including a retry without a session. */
        const val MISSING_LONG_EXTRA = Long.MIN_VALUE

        /** Parses the intent contract; an unknown action or a missing identity is not a request. */
        fun fromExtras(
            action: String?,
            sequence: Long?,
            processId: String?,
            openId: Long? = null,
            snapshotRevision: Long? = null,
            settingId: String? = null,
            value: Value? = null,
            presetModel: String? = null,
            presetName: String? = null,
            presetRevision: Long? = null,
        ): DeviceActionRequest? {
            val parsed = when (action) {
                ACTION_DISCONNECT_NAME -> DeviceAction.DISCONNECT
                ACTION_RETRY_NAME -> DeviceAction.RETRY
                ACTION_QUICK_PRESET_NAME -> DeviceAction.QUICK_PRESET
                ACTION_SET_SETTING_NAME -> DeviceAction.SET_SETTING
                else -> return null
            }
            val request = DeviceActionRequest(
                action = parsed,
                sequence = sequence ?: return null,
                processId = processId ?: return null,
                openId = openId?.takeUnless { it == MISSING_LONG_EXTRA },
                snapshotRevision = snapshotRevision,
                settingId = settingId,
                value = value,
                presetModel = presetModel,
                presetName = presetName,
                presetRevision = presetRevision?.takeUnless { it == MISSING_LONG_EXTRA },
            )
            return request.takeIf { it.isComplete() }
        }
    }
}

/** The identity of the current process, so an action of a previous process is ignored. */
object DeviceActionProcess {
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
internal class DeviceActionHandler(
    private val currentSequence: () -> Long,
    private val processId: String,
    private val disconnect: suspend (DeviceActionRequest) -> Unit,
    private val retry: suspend (DeviceActionRequest) -> Unit,
    private val applyStoredQuickPreset: suspend (DeviceActionRequest) -> Unit = {},
    private val setSetting: suspend (DeviceActionRequest) -> Unit = {},
    /** The revision of the displayed snapshot, when the caller has one to compare. */
    private val currentSnapshotRevision: (() -> Long)? = null,
    /** The ID of the session that currently owns the displayed state, when known. */
    private val currentOpenId: (() -> Long?)? = null,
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

        /** A different open owns the displayed state. */
        STALE_SESSION,

        /** The phone link is gone or needs a fresh synchronization before a write may run. */
        PHONE_LINK,
    }

    suspend fun handle(request: DeviceActionRequest): Result {
        if (request.processId != processId) {
            return Result.Ignored(Reason.PROCESS)
        }
        if (request.sequence != currentSequence()) {
            return Result.Ignored(Reason.STALE_REVISION)
        }
        if (request.snapshotRevision != null && currentSnapshotRevision != null &&
            request.snapshotRevision != currentSnapshotRevision()
        ) {
            return Result.Ignored(Reason.STALE_REVISION)
        }
        if (request.openId != null && currentOpenId != null &&
            request.openId != currentOpenId()
        ) {
            return Result.Ignored(Reason.STALE_SESSION)
        }
        // The phone-link check runs inside the same broadcast budget as the action itself: a slow gate
        // read (for example a presenter lock held during a surface publication) must not keep the
        // receiver alive past its budget.
        val isWrite = request.action == DeviceAction.QUICK_PRESET ||
            request.action == DeviceAction.SET_SETTING
        var blocked = false
        val completed = withTimeoutOrNull(timeoutMillis) {
            if (isWrite && writesBlocked?.invoke() == true) {
                blocked = true
            } else {
                when (request.action) {
                    DeviceAction.DISCONNECT -> disconnect(request)
                    DeviceAction.RETRY -> retry(request)
                    DeviceAction.QUICK_PRESET -> applyStoredQuickPreset(request)
                    DeviceAction.SET_SETTING -> setSetting(request)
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
