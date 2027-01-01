package io.github.sckrat.openscl4.ui.sound

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.LayoutDirection
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The factory profile row hints at profiles hidden beyond a scrollable edge with a gradient fade.
 *
 * The fade model drives the row's draw pass: each fade covers the edge strip from the surface color at
 * the outer edge to transparent inward, and only an edge with hidden content gets one.
 */
class PresetEdgeFadesTest {
    private val width = 320f
    private val fadeWidth = 20f
    private val fadeColor = Color(0xFF102030)

    @Test
    fun bothEdgesFadeWhileProfilesAreHiddenOnBothSides() {
        val fades = presetEdgeFades(
            width = width,
            fadeWidth = fadeWidth,
            fadeColor = fadeColor,
            canScrollBackward = true,
            canScrollForward = true,
            layoutDirection = LayoutDirection.Ltr,
        )
        assertEquals(2, fades.size)
        assertEquals(
            PresetEdgeFade(0f, fadeWidth, listOf(fadeColor, Color.Transparent)),
            fades[0],
        )
        assertEquals(
            PresetEdgeFade(width - fadeWidth, width, listOf(Color.Transparent, fadeColor)),
            fades[1],
        )
    }

    @Test
    fun edgeFadesOnlyAppearWhereContentIsHidden() {
        val atStart = presetEdgeFades(width, fadeWidth, fadeColor, false, true, LayoutDirection.Ltr)
        assertEquals(
            listOf(PresetEdgeFade(width - fadeWidth, width, listOf(Color.Transparent, fadeColor))),
            atStart,
        )

        val atEnd = presetEdgeFades(width, fadeWidth, fadeColor, true, false, LayoutDirection.Ltr)
        assertEquals(
            listOf(PresetEdgeFade(0f, fadeWidth, listOf(fadeColor, Color.Transparent))),
            atEnd,
        )

        val fitsOnScreen = presetEdgeFades(width, fadeWidth, fadeColor, false, false, LayoutDirection.Ltr)
        assertTrue("no edge fade without hidden profiles", fitsOnScreen.isEmpty())
    }

    @Test
    fun rtlKeepsTheFadeOnThePhysicalEdgeWithHiddenContent() {
        // RTL lays out the row start on the right, so hidden end content sits at the physical left edge.
        val atStart = presetEdgeFades(width, fadeWidth, fadeColor, false, true, LayoutDirection.Rtl)
        assertEquals(
            listOf(PresetEdgeFade(0f, fadeWidth, listOf(fadeColor, Color.Transparent))),
            atStart,
        )

        val atEnd = presetEdgeFades(width, fadeWidth, fadeColor, true, false, LayoutDirection.Rtl)
        assertEquals(
            listOf(PresetEdgeFade(width - fadeWidth, width, listOf(Color.Transparent, fadeColor))),
            atEnd,
        )
    }
}
