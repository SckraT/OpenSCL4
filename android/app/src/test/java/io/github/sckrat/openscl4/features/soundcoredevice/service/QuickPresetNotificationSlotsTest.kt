package io.github.sckrat.openscl4.features.soundcoredevice.service

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class QuickPresetNotificationSlotsTest {
    @Test
    fun missingPresetsDoNotShiftTheRemainingSlot() {
        val slots = versionedQuickPresetNotificationSlots(
            listOf("deleted", "kept", "outside the slot limit"),
            mapOf("kept" to 15L, "outside the slot limit" to 20L),
        )

        assertEquals(listOf(VersionedQuickPresetNotificationSlot(slotIndex = 1, name = "kept", revision = 15L)), slots)
    }

    @Test
    fun bothSlotsKeepTheirRecordRevisions() {
        val slots =
            versionedQuickPresetNotificationSlots(listOf("first", "second"), mapOf("first" to 3L, "second" to 7L))

        assertEquals(
            listOf(
                VersionedQuickPresetNotificationSlot(slotIndex = 0, name = "first", revision = 3L),
                VersionedQuickPresetNotificationSlot(slotIndex = 1, name = "second", revision = 7L),
            ),
            slots,
        )
    }

    @Test
    fun emptySlotsDoNotOfferButtons() {
        assertTrue(versionedQuickPresetNotificationSlots(emptyList(), emptyMap()).isEmpty())
        assertEquals(
            emptyList<VersionedQuickPresetNotificationSlot>(),
            versionedQuickPresetNotificationSlots(listOf(null, null), mapOf("unused" to 1L)),
        )
    }
}
