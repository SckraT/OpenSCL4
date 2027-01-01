package io.github.sckrat.openscl4.features.modular

import io.github.sckrat.openscl4.lib.bindings.AvailabilityReason
import io.github.sckrat.openscl4.lib.bindings.ClientSettingAvailability
import io.github.sckrat.openscl4.lib.bindings.ClientSettingControl
import io.github.sckrat.openscl4.lib.bindings.clientSettingsPresentation
import io.github.sckrat.openscl4.lib.wrapper.Setting

/**
 * The confirmed shared catalog arranged for the existing device-settings screens.
 *
 * Every setting, its category and its availability come from one [SessionSnapshot], the catalog of the
 * displayed revision. The mapper neither adds settings by model nor derives availability from a cached copy:
 * a row absent from the catalog stays absent, and a ReadOnly/Unavailable row keeps the reason the shared
 * catalog published for it. The local equalizer-profile actions are collected in [localProfileEntries]
 * instead of the generic setting list, so their dedicated screen keeps the saved-profile, import and
 * export actions and the legacy editors never render a fallback row for them.
 */
internal data class ModularDeviceSettingsContent(
    /** Legacy model key used by the shared presentation helpers (for example `SoundcoreA3954`). */
    val deviceModel: String,
    val firmware: String?,
    val byCategory: Map<String, List<Pair<String, Setting>>>,
    val settings: List<Pair<String, Setting>>,
    val availability: Map<String, ClientSettingAvailability>,
    val controls: Map<String, ClientSettingControl>,
    /** The catalog rows of the local profile commands, grouped for the dedicated profiles page. */
    val localProfileEntries: List<SessionCatalogEntry> = emptyList(),
    /** Remembered sources of the displayed revision, when the device reports a complete list. */
    val peers: List<SessionPeer>?,
)

internal fun SessionSnapshot.toDeviceSettingsContent(): ModularDeviceSettingsContent {
    val grouped = LinkedHashMap<String, MutableList<Pair<String, Setting>>>()
    val availability = LinkedHashMap<String, ClientSettingAvailability>()
    val settings = mutableListOf<Pair<String, Setting>>()
    val localProfileEntries = mutableListOf<SessionCatalogEntry>()
    for (entry in catalog) {
        if (entry.category == LOCAL_PROFILE_CATEGORY) {
            localProfileEntries += entry
            continue
        }
        grouped.getOrPut(entry.category) { mutableListOf() } += entry.settingId to entry.setting
        settings += entry.settingId to entry.setting
        // The catalog's availability is the shared ClientSettingAvailability mapped to the session vocabulary.
        // It is mapped back here so the existing shared editors keep rendering the same row reason.
        availability[entry.settingId] = entry.availability.toClientSettingAvailability()
    }
    val controls = clientSettingsPresentation(settings.toMap(), emptyList()).controls
    return ModularDeviceSettingsContent(
        deviceModel = legacyDeviceModelKey(model),
        firmware = firmware,
        byCategory = grouped,
        settings = settings,
        availability = availability,
        controls = controls,
        localProfileEntries = localProfileEntries,
        peers = peers,
    )
}

private const val LOCAL_PROFILE_CATEGORY = "equalizerImportExport"

/** The confirmed snapshot of a connection, retained through recovery and a typed loss. */
internal fun DeviceSessionState.snapshot(): SessionSnapshot? = view.connection.confirmedSnapshot()

internal fun SessionConnection.confirmedSnapshot(): SessionSnapshot? = when (this) {
    is SessionConnection.Ready -> snapshot
    is SessionConnection.Reconnecting -> lastConfirmed
    is SessionConnection.ReadOnly -> lastConfirmed
    is SessionConnection.Failed -> lastConfirmed
    else -> null
}

/** Shared display rules use the legacy enum spelling, while the modular snapshot publishes the public code. */
internal fun legacyDeviceModelKey(model: String): String =
    if (model.startsWith("Soundcore")) model else "Soundcore$model"

/** The catalog publishes [ClientSettingAvailability]; this is the exact inverse of the session mapping. */
internal fun SessionAvailability.toClientSettingAvailability(): ClientSettingAvailability = when (this) {
    SessionAvailability.Available -> ClientSettingAvailability.Available

    is SessionAvailability.ReadOnly -> ClientSettingAvailability.ReadOnly(
        reason.toAvailabilityReason(),
    )

    is SessionAvailability.Unavailable -> ClientSettingAvailability.Unavailable(
        reason.toAvailabilityReason(),
    )
}

private fun SessionAvailabilityReason.toAvailabilityReason(): AvailabilityReason = when (this) {
    SessionAvailabilityReason.MODEL_WITHOUT_WRITE -> AvailabilityReason.MODEL_WITHOUT_WRITE

    SessionAvailabilityReason.REQUIRES_BOTH_EARBUDS -> AvailabilityReason.REQUIRES_BOTH_EARBUDS

    SessionAvailabilityReason.NO_READ_BACK -> AvailabilityReason.NO_READ_BACK

    // These three session reasons all mean the shared availability rule has no confirmed device state to use.
    // Catalog rows originate as ClientSettingAvailability, whose only no-state reason is NO_DEVICE_STATE.
    SessionAvailabilityReason.NO_DEVICE_STATE,
    SessionAvailabilityReason.NOT_REPORTED,
    SessionAvailabilityReason.WRITE_NOT_ADMITTED,
    -> AvailabilityReason.NO_DEVICE_STATE
}

/**
 * Values that belong to the Bluetooth link instead of a setting the device can hold.
 *
 * While the phone-link gate blocks control, the screen still shows the rest of the last confirmed
 * read-only catalog, but battery, charging and firmware readings are not current and must not be
 * presented as confirmed values.
 */
private val PHONE_LINK_DEPENDENT_INFORMATION_SETTING_IDS = setOf(
    "firmwareVersion",
    "firmwareVersionLeft",
    "firmwareVersionRight",
    "caseFirmwareVersion",
    "batteryLevel",
    "batteryLevelLeft",
    "batteryLevelRight",
    "caseBatteryLevel",
    "isCharging",
    "isChargingLeft",
    "isChargingRight",
)

internal fun ModularDeviceSettingsContent.withoutPhoneLinkDependentValues(): ModularDeviceSettingsContent {
    val filteredSettings = settings.filterNot { it.first in PHONE_LINK_DEPENDENT_INFORMATION_SETTING_IDS }
    return copy(
        firmware = null,
        settings = filteredSettings,
        byCategory = byCategory.mapValues { (_, rows) ->
            rows.filterNot { it.first in PHONE_LINK_DEPENDENT_INFORMATION_SETTING_IDS }
        }.filterValues { it.isNotEmpty() },
        availability = availability.filterKeys { it !in PHONE_LINK_DEPENDENT_INFORMATION_SETTING_IDS },
        controls = controls.filterKeys { it !in PHONE_LINK_DEPENDENT_INFORMATION_SETTING_IDS },
    )
}
