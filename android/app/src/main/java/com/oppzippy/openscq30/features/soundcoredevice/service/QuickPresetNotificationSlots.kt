package com.oppzippy.openscq30.features.soundcoredevice.service

/** The number of quick preset slots that get a button in the notification. */
const val QUICK_PRESET_NOTIFICATION_SLOT_COUNT = 2

data class QuickPresetNotificationSlot(val slotIndex: Int, val name: String)

/**
 * Maps the stored quick preset slots to the buttons shown in the notification. Empty slots are skipped, but the
 * remaining slots keep their original index, since that index is what the notification's broadcast uses to look the
 * preset back up in [slotNames].
 */
fun quickPresetNotificationSlots(slotNames: List<String?>): List<QuickPresetNotificationSlot> = slotNames
    .take(QUICK_PRESET_NOTIFICATION_SLOT_COUNT)
    .mapIndexedNotNull { index, name -> name?.let { QuickPresetNotificationSlot(index, it) } }

/**
 * Replaces slots that refer to a quick preset that no longer exists with empty slots. Indices are preserved, so slots
 * after a removed one still line up with the indices handed out by [quickPresetNotificationSlots].
 */
fun retainExistingQuickPresets(slotNames: List<String?>, existingNames: Set<String>): List<String?> =
    slotNames.map { name -> name?.takeIf { it in existingNames } }

/** One quick preset button together with the version of the stored record it was built from. */
data class VersionedQuickPresetNotificationSlot(val slotIndex: Int, val name: String, val revision: Long)

/**
 * Maps the stored quick preset slots to the versioned buttons of the modular device notification.
 *
 * A slot whose name has no stored version is dropped instead of drawn: the record cannot be confirmed to exist, and a
 * button built without its version could not be bound to the record it names. The remaining slots keep their original
 * index, exactly like [quickPresetNotificationSlots], so a button still looks its preset back up in [slotNames].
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
