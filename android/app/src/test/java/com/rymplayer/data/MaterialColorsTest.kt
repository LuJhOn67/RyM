package com.rymplayer.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class MaterialColorsTest {
    @Test
    fun colorsGoThereAndBack() {
        for (c in MaterialColors.SWATCHES + listOf(0xFF000000.toInt(), 0xFFFFFFFF.toInt(), 0xFF808080.toInt())) {
            val (l, ch, h) = MaterialColors.toLch(c)
            val back = MaterialColors.Palette(h, ch).tone(kotlin.math.round(l).toInt())
            // Same hue and colorfulness at a whole-number lightness: close to the start.
            assertTrue("${MaterialColors.hex(c)} -> ${MaterialColors.hex(back)}", MaterialColors.near(c, back, 6))
        }
    }

    @Test
    fun tonesGetLighter() {
        val p = MaterialColors.Palette(300.0, 40.0)
        assertEquals(0xFF000000.toInt(), p.tone(0))
        assertEquals(0xFFFFFFFF.toInt(), p.tone(100))
        var last = -1.0
        for (t in 0..100 step 10) {
            val l = MaterialColors.toLch(p.tone(t)).first
            assertTrue("tone $t: L* $l", l > last)
            last = l
        }
    }

    @Test
    fun textAlwaysReads() {
        // Whatever the color and style, text on its background keeps Material's contrast.
        for (seed in MaterialColors.SWATCHES) for (dark in listOf(true, false)) for (style in MaterialColors.Style.entries) for (black in listOf(false, true)) {
            val r = MaterialColors.scheme(seed, dark, style, black && dark)
            val what = "${MaterialColors.hex(seed)} dark=$dark $style black=$black"
            assertTrue("$what onSurface", MaterialColors.contrast(r.onSurface, r.surface) >= 7.0)
            assertTrue("$what onSurfaceVariant", MaterialColors.contrast(r.onSurfaceVariant, r.surface) >= 4.5)
            assertTrue("$what onPrimary", MaterialColors.contrast(r.onPrimary, r.primary) >= 4.5)
            assertTrue("$what onPrimaryContainer", MaterialColors.contrast(r.onPrimaryContainer, r.primaryContainer) >= 4.5)
            assertTrue("$what onSecondaryContainer", MaterialColors.contrast(r.onSecondaryContainer, r.secondaryContainer) >= 4.5)
        }
    }

    @Test
    fun theHueFollowsTheSeed() {
        val blue = MaterialColors.scheme(0xFF0061A4.toInt(), dark = true)
        val red = MaterialColors.scheme(0xFFB3261E.toInt(), dark = true)
        val hb = MaterialColors.toLch(blue.primary).third
        val hr = MaterialColors.toLch(red.primary).third
        assertTrue("blue $hb, red $hr", kotlin.math.abs(hb - hr) > 90)
        // Pure black: the pages are black, the tiles a little lighter.
        val black = MaterialColors.scheme(0xFF0061A4.toInt(), dark = true, black = true)
        assertEquals(0xFF000000.toInt(), black.background)
        assertTrue(MaterialColors.toLch(black.surfaceContainerHigh).first > 5)
        // Greys only.
        assertTrue(MaterialColors.toLch(MaterialColors.scheme(0xFF0061A4.toInt(), true, MaterialColors.Style.Mono).primary).second < 1.5)
    }

    @Test
    fun hexReadsAndWrites() {
        assertEquals(0xFF6750A4.toInt(), MaterialColors.parseHex("#6750a4"))
        assertEquals(0xFF6750A4.toInt(), MaterialColors.parseHex("6750A4"))
        assertEquals(null, MaterialColors.parseHex("#12345"))
        assertEquals(null, MaterialColors.parseHex("red"))
        assertEquals("#6750A4", MaterialColors.hex(0xFF6750A4.toInt()))
    }
}
