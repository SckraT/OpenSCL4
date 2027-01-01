package io.github.sckrat.openscl4.widget

import io.github.sckrat.openscl4.features.modular.DeviceActionProcess
import io.github.sckrat.openscl4.lib.bindings.AvailabilityReason
import io.github.sckrat.openscl4.lib.wrapper.Setting
import kotlinx.serialization.ExperimentalSerializationApi
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonIgnoreUnknownKeys

@Serializable
@SerialName("widget-state")
internal sealed class SettingWidgetState {
    @Serializable
    @SerialName("disconnected")
    data class Disconnected(val sequence: Long? = null, val publicationProcess: String? = null) : SettingWidgetState()

    /**
     * The session's confirmed state.
     *
     * Only the public model code, firmware-independent values and write admission codes are persisted; the
     * modular boundary carries no MAC address or serial number, so the widget cannot reveal one. A missing
     * [deviceName] renders the localized fallback name instead of any identifier.
     */
    @Serializable
    @SerialName("modular")
    @OptIn(ExperimentalSerializationApi::class)
    @JsonIgnoreUnknownKeys
    data class Modular(
        val deviceName: String? = null,
        val firmware: String? = null,
        val mode: String? = null,
        val equalizerGains: List<Int>? = null,
        val ldac: Boolean? = null,
        val connection: String = MODULAR_CONNECTION_READY,
        /** The surface revision the actions in this widget state are addressed to. */
        val sequence: Long = 0L,
        /** The session that published the revision, so an action of a replaced session is rejected. */
        @SerialName("sessionTokenGeneration")
        val openId: Long? = null,
        /** The typed loss cause code, when the session is lost. */
        val failureCode: String? = null,
        /** The session revision of the snapshot, checked again by the service before a widget write. */
        @SerialName("viewRevision")
        val snapshotRevision: Long = 0L,
        /** The settings configured for this widget, read from the catalog of the same revision. */
        val rows: List<WidgetSetting> = emptyList(),
        val canRetry: Boolean = true,
        /** Volatile publication identity, not a device identifier. No previous-process cache can mint a new action. */
        val publicationProcess: String? = null,
    ) : SettingWidgetState()
}

/** Connection codes of [SettingWidgetState.Modular]. */
internal const val MODULAR_CONNECTION_CONNECTING = "CONNECTING"
internal const val MODULAR_CONNECTION_READY = "READY"
internal const val MODULAR_CONNECTION_RECONNECTING = "RECONNECTING"
internal const val MODULAR_CONNECTION_LOST = "LOST"

/**
 * A selected setting the widget draws: its control, its value when it cannot be changed, or the reason it has no value
 * to draw.
 */
@Serializable
@SerialName("widget-setting")
internal sealed class WidgetSetting {
    @Serializable
    @SerialName("editable")
    data class Editable(val settingId: String, val setting: Setting) : WidgetSetting()

    /** A confirmed information row: a value the widget can show but never a control. */
    @Serializable
    @SerialName("information")
    data class Information(val settingId: String, val setting: Setting) : WidgetSetting()

    @Serializable
    @SerialName("read-only")
    data class ReadOnly(val settingId: String, val setting: Setting, val reason: AvailabilityReason) : WidgetSetting()

    @Serializable
    @SerialName("blocked")
    data class Blocked(val settingId: String, val reason: AvailabilityReason) : WidgetSetting()
}

/**
 * A previous-version/previous-process projection is deliberately not restored as confirmed device state.
 * The 1.x Connected/Disconnected and the former fully qualified Modular discriminators were caches,
 * never configuration; they fall back to Disconnected. Per-model selections and compact layout live in
 * separate preference keys. Even a readable new-format snapshot must have been published by this process.
 */
internal fun decodeWidgetState(json: String?, process: String = DeviceActionProcess.id): SettingWidgetState = try {
    when (val decoded = json?.let { Json.decodeFromString<SettingWidgetState>(it) }) {
        is SettingWidgetState.Modular -> if (decoded.isUsableIn(process)) decoded else SettingWidgetState.Disconnected()

        is SettingWidgetState.Disconnected ->
            if (decoded.publicationProcess == process && decoded.sequence != null && decoded.sequence >= 0L) {
                decoded
            } else {
                SettingWidgetState.Disconnected()
            }

        else -> SettingWidgetState.Disconnected()
    }
} catch (_: IllegalArgumentException) {
    SettingWidgetState.Disconnected()
}

private fun SettingWidgetState.Modular.isUsableIn(process: String): Boolean {
    if (publicationProcess != process || sequence <= 0) return false
    val hasEditable = rows.any { it is WidgetSetting.Editable }
    return when (connection) {
        MODULAR_CONNECTION_READY -> !hasEditable || (openId != null && snapshotRevision >= 0)
        MODULAR_CONNECTION_CONNECTING, MODULAR_CONNECTION_RECONNECTING, MODULAR_CONNECTION_LOST -> !hasEditable
        else -> false
    }
}
