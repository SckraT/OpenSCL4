package io.github.sckrat.openscl4.ui.sound

import io.github.sckrat.openscl4.features.equalizer.storage.LegacyEqualizerProfile
import io.github.sckrat.openscl4.lib.bindings.ClientTransferProfile
import io.github.sckrat.openscl4.lib.bindings.clientEqualizerDeviceValues
import io.github.sckrat.openscl4.lib.bindings.clientParseProfiles
import io.github.sckrat.openscl4.lib.bindings.clientPreviewImport
import io.github.sckrat.openscl4.lib.bindings.clientProfileWriteNames
import io.github.sckrat.openscl4.lib.bindings.clientProfilesJson
import io.github.sckrat.openscl4.lib.wrapper.Equalizer

internal typealias TransferProfile = ClientTransferProfile

internal fun parseProfiles(text: String): List<TransferProfile>? = clientParseProfiles(text)

internal fun profilesJson(profiles: List<TransferProfile>): String = clientProfilesJson(profiles)

/** Validate names as a recipient with an empty library would, while keeping the original spellings. */
internal fun exportDocument(profiles: List<TransferProfile>): String? {
    if (profiles.isEmpty() || clientPreviewImport(profiles, emptyList(), null).isEmpty()) return null
    return profilesJson(profiles)
}

internal enum class ImportStatus { New, Replaces, WrongBandCount, OutOfRange }

internal data class ImportPreviewItem(val profile: TransferProfile, val status: ImportStatus) {
    val isValid get() = status == ImportStatus.New || status == ImportStatus.Replaces
}

internal fun profileWriteName(name: String, existingNames: List<String>): String =
    clientProfileWriteNames(listOf(name), existingNames).single()

internal fun previewImport(
    profiles: List<TransferProfile>,
    existingNames: Collection<String>,
    equalizer: Equalizer?,
): List<ImportPreviewItem> {
    val existing = existingNames.toList()
    val statuses = clientPreviewImport(profiles, existing, equalizer)
    if (statuses.isEmpty()) return emptyList()
    val names = clientProfileWriteNames(profiles.map { it.name }, existing)
    return statuses.mapIndexed { index, status ->
        ImportPreviewItem(profiles[index].copy(name = names[index]), ImportStatus.valueOf(status))
    }
}

internal fun TransferProfile.deviceValues(fractionDigits: Short): List<Short> =
    clientEqualizerDeviceValues(this, fractionDigits)

internal fun LegacyEqualizerProfile.toTransferProfile() = TransferProfile(name, getVolumeAdjustments())

/** Builds the catalog import document for the old Room profiles moved by the manual banner. */
internal fun legacyProfilesImportDocument(profiles: List<LegacyEqualizerProfile>): String =
    profilesJson(profiles.map { it.toTransferProfile() })

internal fun unmigratedLegacyProfiles(
    legacy: List<LegacyEqualizerProfile>,
    customNames: Collection<String>,
): List<LegacyEqualizerProfile> {
    val keys = clientProfileWriteNames(legacy.map { it.name }, customNames.toList())
    return legacy.filterIndexed { index, _ ->
        keys[index].isNotEmpty() && keys[index] !in customNames
    }
}
