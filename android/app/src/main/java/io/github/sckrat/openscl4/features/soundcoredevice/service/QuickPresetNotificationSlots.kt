package io.github.sckrat.openscl4.features.soundcoredevice.service

/** The number of quick preset slots that get a button in the notification. */
const val QUICK_PRESET_NOTIFICATION_SLOT_COUNT = 2

/** One quick preset button together with the version of the stored record it was built from. */
data class VersionedQuickPresetNotificationSlot(val slotIndex: Int, val name: String, val revision: Long)

/**
 * Maps the stored quick preset slots to the versioned buttons of the modular device notification.
 *
 * A slot whose name has no stored version is dropped instead of drawn: the record cannot be confirmed to exist, and a
 * button built without its version could not be bound to the record it names. The remaining slots keep their original
 * index, so a button still looks its preset back up in [slotNames].
 */
fun versionedQuickPresetNotificationSlots(
    slotNames: List<String?>,
    storedRevisions: Map<String, Long>,
): List<VersionedQuickPresetNotificationSlot> = slotNames
    .take(QUICK_PRESET_NOTIFICATION_SLOT_COUNT)
    .mapIndexedNotNull { index, name ->
        val revision = name?.let(storedRevisions::get) ?: return@mapIndexedNotNull null
        VersionedQuickPresetNotificationSlot(index, name, revision)
    }
