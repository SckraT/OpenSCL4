package com.oppzippy.openscq30.ui.devicesettings

import com.oppzippy.openscq30.features.modular.ModularPilotPeer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Test

class ModularPeerSourceLabelsTest {
    @Test
    fun uniqueReportedNamesLabelTheirOwnOpaquePeerAndStayWithItOnReorder() {
        val memory = ModularSourceLabelMemory()
        val phone = ModularPilotPeer(id = 11L, connected = true, sourceName = "Pixel 8 Pro")
        val desktop = ModularPilotPeer(id = 12L, connected = false, sourceName = "  Desktop  ")

        val labels = memory.labels(listOf(phone, desktop))

        assertEquals(ModularSourceLabel.Name("Pixel 8 Pro"), labels[phone.id])
        assertEquals(ModularSourceLabel.Name("Desktop"), labels[desktop.id])
        assertEquals(
            labels,
            memory.labels(listOf(desktop.copy(connected = true), phone.copy(connected = false))),
        )
    }

    @Test
    fun aSingleControllingClaimStaysResolvedAsPublishedByTheBridge() {
        val memory = ModularSourceLabelMemory()
        val phone = ModularPilotPeer(
            id = 81L,
            connected = true,
            controlsThisDevice = true,
            sourceName = "Pixel",
        )
        val desktop = ModularPilotPeer(
            id = 82L,
            connected = true,
            controlsThisDevice = false,
            sourceName = "Desktop",
        )
        val single = memory.presentation(listOf(phone, desktop))
        assertEquals(true, single.controlsThisDevice[phone.id])
        assertEquals(false, single.controlsThisDevice[desktop.id])
    }

    @Test
    fun duplicateControllingClaimsArePresentedAsUnresolved() {
        val memory = ModularSourceLabelMemory()
        val first = ModularPilotPeer(
            id = 83L,
            connected = true,
            controlsThisDevice = true,
            sourceName = "Same",
        )
        val second = ModularPilotPeer(
            id = 84L,
            connected = true,
            controlsThisDevice = true,
            sourceName = "Same",
        )
        val foreign = ModularPilotPeer(
            id = 85L,
            connected = true,
            controlsThisDevice = false,
            sourceName = "Desktop",
        )

        val presentation = memory.presentation(listOf(first, second, foreign))

        assertEquals(
            "a bridge invariant violation never renders a controlling phone",
            mapOf(first.id to null, second.id to null, foreign.id to null),
            presentation.controlsThisDevice,
        )
        assertEquals(ModularSourceLabel.Fallback(1), presentation.labels[first.id])
        assertEquals(ModularSourceLabel.Fallback(2), presentation.labels[second.id])
        assertEquals(ModularSourceLabel.Name("Desktop"), presentation.labels[foreign.id])
        assertEquals(
            "the unresolved presentation keeps the duplicate fallbacks stable on reorder",
            presentation,
            memory.presentation(listOf(second, foreign, first)),
        )
    }

    @Test
    fun aChangedPeerListInvalidatesAPendingSelection() {
        val peer = ModularPilotPeer(id = 91L, connected = true, controlsThisDevice = null, sourceName = "Pixel")
        val list = listOf(peer)
        val selection = ModularSourceSelection(peer.id, list)

        assertEquals(peer, selection.currentPeer(list))
        assertEquals(
            null,
            selection.currentPeer(list + ModularPilotPeer(id = 92L, connected = true)),
        )
        assertEquals(null, selection.currentPeer(listOf(peer.copy(controlsThisDevice = false))))
        assertEquals(
            null,
            selection.currentPeer(listOf(ModularPilotPeer(id = 92L, connected = false), peer)),
        )
    }

    @Test
    fun duplicateNamesNeverRenderTwoThisPhoneLabels() {
        val memory = ModularSourceLabelMemory()
        val first = ModularPilotPeer(
            id = 71L,
            connected = true,
            controlsThisDevice = true,
            sourceName = "Same",
        )
        val second = ModularPilotPeer(
            id = 72L,
            connected = false,
            controlsThisDevice = false,
            sourceName = "Same",
        )

        val labels = memory.labels(listOf(first, second))

        assertEquals(ModularSourceLabel.ThisPhone, labels[first.id])
        assertEquals(ModularSourceLabel.Fallback(1), labels[second.id])
        assertEquals(
            "a reorder keeps the fallback of the same opaque token",
            labels,
            memory.labels(listOf(second, first)),
        )
    }

    @Test
    fun duplicateNamesUseDistinctStableFallbacksAndTheControllingPhoneIsNamed() {
        val memory = ModularSourceLabelMemory()
        val phone = ModularPilotPeer(
            id = 21L,
            connected = true,
            controlsThisDevice = true,
            sourceName = "Soundcore",
        )
        val desktop = ModularPilotPeer(id = 22L, connected = false, sourceName = "soundcore")

        val labels = memory.labels(listOf(phone, desktop))

        assertEquals(ModularSourceLabel.ThisPhone, labels[phone.id])
        assertEquals(ModularSourceLabel.Fallback(1), labels[desktop.id])
    }

    @Test
    fun duplicateFallbacksAreStableOnReorderAndNeverReusedByAnotherOpaqueToken() {
        val memory = ModularSourceLabelMemory()
        val first = ModularPilotPeer(id = 31L, connected = true, sourceName = "Same")
        val second = ModularPilotPeer(id = 32L, connected = false, sourceName = "Same")
        val third = ModularPilotPeer(id = 33L, connected = false, sourceName = "Same")
        val before = memory.labels(listOf(first, second, third))
        assertEquals(
            listOf(
                ModularSourceLabel.Fallback(1),
                ModularSourceLabel.Fallback(2),
                ModularSourceLabel.Fallback(3),
            ),
            listOf(before.getValue(first.id), before.getValue(second.id), before.getValue(third.id)),
        )

        assertEquals(before, memory.labels(listOf(third, first, second)))

        // A replaced record has a new opaque token and must not inherit the removed row's fallback.
        val replacement = ModularPilotPeer(id = 44L, connected = false, sourceName = "Same")
        val after = memory.labels(listOf(third, second, replacement))
        assertEquals(ModularSourceLabel.Fallback(3), after[third.id])
        assertEquals(ModularSourceLabel.Fallback(2), after[second.id])
        assertEquals(ModularSourceLabel.Fallback(4), after[replacement.id])
        assertNotEquals(before[first.id], after[replacement.id])
    }

    @Test
    fun missingBlankMalformedAndOversizedNamesUseLocalizedFallbackOrdinals() {
        val memory = ModularSourceLabelMemory()
        val missing = ModularPilotPeer(id = 51L, connected = true)
        val blank = ModularPilotPeer(id = 52L, connected = false, sourceName = " \t ")
        val control = ModularPilotPeer(id = 53L, connected = false, sourceName = "Bad\u0007Name")
        val replacement = ModularPilotPeer(id = 54L, connected = false, sourceName = "Bad\uFFFDName")
        val bidi = ModularPilotPeer(id = 55L, connected = false, sourceName = "Evil\u202EName")
        val oversized = ModularPilotPeer(id = 56L, connected = false, sourceName = "Я".repeat(17))

        val labels = memory.labels(listOf(missing, blank, control, replacement, bidi, oversized))

        assertEquals(
            (1..6).map { ModularSourceLabel.Fallback(it) },
            labels.values.toList(),
        )
    }
}
